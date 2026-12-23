//! Firmware updates: choose an image, enter the loader with the top left key, install and
//! verify it, then reconnect and compare the settings.

use super::{State, Tone};
use crate::device::{Port, loader};
use config_protocol::{LoaderState, LoaderStep, Request, Response};
use neuron_loader::{Image, Stage};
use rune::{FileDialogOptions, FileHandle, Tx};
use semver::Version;
use std::sync::Arc;

/// Status polls while waiting for the key, about thirty seconds of round trips.
const POLLS: u32 = 3000;

#[derive(Clone)]
pub struct Firmware {
    pub name: String,
    pub image: Arc<Image>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Flash {
    #[default]
    Idle,
    Downloading,
    /// The owner is asked to confirm before anything is sent.
    Confirm,
    /// Armed and waiting for the top left key.
    Key,
    /// The keyboard is restarting into its loader.
    Entering,
    /// The browser needs the owner to choose the loader's serial port.
    Port {
        error: Option<String>,
        usb: (u16, u16),
        loader: (u16, u16),
    },
    Running {
        stage: Stage,
        done: usize,
        total: usize,
    },
    /// Installed and started; waiting for the keyboard to come back.
    Restarting,
    Done,
    Failed(String),
}

impl Flash {
    /// Whether an update is under way and the page should not be left to chance.
    pub fn busy(&self) -> bool {
        !matches!(
            self,
            Self::Idle | Self::Confirm | Self::Done | Self::Failed(_)
        )
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum FirmwareStatus {
    #[default]
    Unavailable,
    Checking,
    Current,
    Update(Version),
    Newer(Version),
    Unknown(Version),
    Failed,
}

impl FirmwareStatus {
    pub fn compare(installed: &str, hosted: &str) -> Self {
        let Ok(hosted) = Version::parse(hosted) else {
            return Self::Failed;
        };
        let Ok(installed) = Version::parse(installed) else {
            return Self::Unknown(hosted);
        };
        match installed.cmp_precedence(&hosted) {
            std::cmp::Ordering::Less => Self::Update(hosted),
            std::cmp::Ordering::Equal => Self::Current,
            std::cmp::Ordering::Greater => Self::Newer(hosted),
        }
    }
}

impl State {
    pub fn available_update(&self) -> Option<&Version> {
        match &self.ready()?.firmware_status {
            FirmwareStatus::Update(version) => Some(version),
            _ => None,
        }
    }

    pub fn check_firmware(&mut self) {
        use firmware_installer::Package;
        if self.simulated() || !Package::hosted() {
            return;
        }
        let Some(target) = self.focus_target().or_else(|| self.dfu_target()) else {
            return;
        };
        let (Some(handle), Some(kb)) = (self.handle.clone(), self.kb.as_mut()) else {
            return;
        };
        if kb.firmware_status == FirmwareStatus::Checking {
            return;
        }
        kb.firmware_status = FirmwareStatus::Checking;
        let id = self.id;
        super::install::run(move || async move {
            let version = Package::hosted_version(target).await;
            handle.update(move |s, _| {
                s.route(id, move |s| {
                    let Some(kb) = &mut s.kb else { return };
                    if kb.firmware_status == FirmwareStatus::Checking {
                        kb.firmware_status = match version {
                            Ok(None) => FirmwareStatus::Unavailable,
                            Ok(Some(v)) => FirmwareStatus::compare(&kb.device.version, &v),
                            Err(_) => FirmwareStatus::Failed,
                        };
                    }
                })
            });
        });
    }

    pub fn hosted_update(&mut self) {
        let (Some(handle), Some(target)) = (self.handle.clone(), self.focus_target()) else {
            return;
        };
        if self.flash.busy() {
            return;
        }
        let id = self.id;
        self.firmware = None;
        self.flash = Flash::Downloading;
        super::install::run(move || async move {
            let result = firmware_installer::Package::controller_bytes(target).await;
            handle.update(move |s, _| {
                if s.id != id || s.flash != Flash::Downloading {
                    return;
                }
                s.flash = Flash::Idle;
                if s.focus_target() != Some(target) {
                    return;
                }
                match result {
                    Ok(bytes) => s.take_firmware("Latest KeyHoarder firmware".into(), Ok(bytes)),
                    Err(why) => s.flash = Flash::Failed(why),
                }
            });
        });
    }

    /// Asks for a firmware image to install.
    pub fn open_firmware(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions::new().filter("Firmware image", &["bin"]);
        let id = self.id;
        tx.pick_file(options, move |s: &mut State, file, _| match file {
            _ if s.id != id => (),
            Ok(Some(file)) => s.read_firmware(file),
            Ok(None) => {}
            Err(e) => s.notify(Tone::Bad, format!("No file dialog: {e}")),
        });
    }

    fn read_firmware(&mut self, file: FileHandle) {
        let name = file.name().to_owned();
        #[cfg(not(target_arch = "wasm32"))]
        self.take_firmware(name, file.read_bytes());
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            let id = self.id;
            wasm_bindgen_futures::spawn_local(async move {
                let result = file.read().await;
                handle.update(move |s, _| {
                    if s.id == id {
                        s.take_firmware(name, result)
                    }
                });
            });
        }
    }

    pub fn take_firmware(&mut self, name: String, bytes: std::io::Result<Vec<u8>>) {
        if self.flash.busy() {
            return;
        }
        let image = match bytes {
            Ok(bytes) => match self.focus_target() {
                Some(target) if !self.simulated() => {
                    firmware_installer::Package::check_neuron(target, &bytes)
                }
                _ => Image::from_bin(&bytes).map_err(|fault| fault.text().to_owned()),
            },
            Err(e) => Err(format!("The image was not read: {e}")),
        };
        match image {
            Ok(image) => {
                self.firmware = Some(Firmware {
                    name,
                    image: Arc::new(image),
                });
                self.flash = Flash::Confirm;
            }
            Err(why) => {
                self.firmware = None;
                self.flash = Flash::Failed(why);
            }
        }
    }

    pub fn focus_target(&self) -> Option<firmware_installer::Target> {
        let kb = self.ready()?;
        firmware_installer::targets().find(|t| {
            t.profile.driver == firmware_installer::Driver::FocusN2
                && (t.keyboard.vendor, t.keyboard.model)
                    == (kb.device.vendor.as_str(), kb.device.model.as_str())
                && (self.simulated() || t.firmware.board == kb.device.board)
        })
    }

    pub fn supports_flash(&self) -> bool {
        self.focus_target().is_some()
    }

    pub fn can_flash(&self) -> bool {
        self.firmware.is_some()
            && !self.flash.busy()
            && self.supports_flash()
            && !self.saving
            && !self.discarding
            && self.ready().is_some_and(|kb| !kb.dirty)
    }

    pub fn cancel_flash(&mut self) {
        if matches!(self.flash, Flash::Confirm | Flash::Done) {
            self.firmware = None;
            self.flash = Flash::Idle;
        }
    }

    /// Arms loader entry. Nothing changes on the keyboard until the key is pressed.
    pub fn start_flash(&mut self) {
        if self.flash != Flash::Confirm || !self.can_flash() {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if !self.simulated() {
            let Some(handle) = self.handle.clone() else {
                return;
            };
            let id = self.id;
            self.flash = Flash::Entering;
            wasm_bindgen_futures::spawn_local(async move {
                let result = firmware_installer::dygma::web::check_before_restart().await;
                handle.update(move |s, _| {
                    if s.id == id && s.flash == Flash::Entering {
                        s.flash = Flash::Confirm;
                        match result {
                            Ok(()) if s.can_flash() => s.arm_flash(),
                            Ok(()) => (),
                            Err(why) => s.fail_flash(why),
                        }
                    }
                });
            });
            return;
        }
        self.arm_flash();
    }

    fn arm_flash(&mut self) {
        self.flash_before = self.baseline.clone();
        self.flash = Flash::Key;
        self.send(&Request::Loader(LoaderStep::Arm), |s, r| match r {
            Response::Loader(LoaderState::Waiting) => s.poll_key(POLLS),
            Response::Loader(LoaderState::Confirmed) => s.enter_loader(),
            _ => s.fail_flash("This keyboard couldn’t start the update."),
        });
    }

    fn poll_key(&mut self, left: u32) {
        if self.flash != Flash::Key {
            return;
        }
        if left == 0 {
            return self.fail_flash("Confirmation timed out. Nothing changed.");
        }
        self.send(&Request::Loader(LoaderStep::Status), move |s, r| match r {
            Response::Loader(LoaderState::Waiting) => s.poll_key(left - 1),
            Response::Loader(LoaderState::Confirmed) => s.enter_loader(),
            _ => s.fail_flash("Confirmation timed out. Nothing changed."),
        });
    }

    fn enter_loader(&mut self) {
        self.send(&Request::Loader(LoaderStep::Confirm), |s, r| match r {
            Response::Loader(LoaderState::Entering) => s.entered_loader(),
            _ => s.fail_flash("The keyboard didn’t restart. Nothing changed."),
        });
    }

    fn entered_loader(&mut self) {
        if self.flash != Flash::Key {
            return;
        }
        let Some(firmware) = self.firmware.clone() else {
            return;
        };
        let simulated = matches!(self.port, Port::Sim(_));
        self.flash = Flash::Entering;
        let Some(target) = self.focus_target() else {
            return self.fail_flash("The keyboard no longer matches the loader.");
        };
        self.close();
        self.link = super::Link::Idle;
        self.page = super::Page::Firmware;
        if simulated {
            let result = loader::simulate(&firmware.image, |_, _, _| {});
            return self.flashed(result, true);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(handle) = self.handle.clone() {
            loader::native::install(firmware.image, handle, target);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            loader::web::install(firmware.image, handle, target.usb(), target.loader(), true);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn choose_loader_port(&mut self) {
        if let (Flash::Port { usb, loader, .. }, Some(firmware), Some(handle)) =
            (&self.flash, self.firmware.clone(), self.handle.clone())
        {
            loader::web::install(firmware.image, handle, *usb, *loader, false);
            self.flash = Flash::Entering;
        }
    }

    pub fn flash_progress(&mut self, stage: Stage, done: usize, total: usize) {
        self.flash = Flash::Running { stage, done, total };
    }

    /// The install ended. On success the keyboard restarts and is connected again.
    pub fn flashed(&mut self, result: Result<(), String>, simulated: bool) {
        match result {
            Err(why) => self.fail_flash(&why),
            Ok(()) => {
                self.flash = Flash::Restarting;
                if simulated {
                    self.connect_demo();
                    self.page = super::Page::Firmware;
                }
            }
        }
    }

    pub fn fail_flash(&mut self, why: &str) {
        self.flash = Flash::Failed(why.to_owned());
        self.flash_before = None;
        self.notify(Tone::Bad, why);
    }

    /// Called when a keyboard finishes loading: closes an update by comparing its settings.
    pub(super) fn settle_flash(&mut self) {
        if self.flash != Flash::Restarting {
            return;
        }
        self.flash = Flash::Done;
        self.page = super::Page::Firmware;
        let same = self.flash_before.take() == self.record().ok();
        if same {
            self.notify(Tone::Good, "Firmware updated. Settings are unchanged.");
        } else {
            self.notify(
                Tone::Bad,
                "Firmware updated, but the settings differ from before. Restore a backup.",
            );
        }
    }
}
