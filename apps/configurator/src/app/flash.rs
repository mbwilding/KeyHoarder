//! Firmware updates: choose an image, confirm with a key press, install and verify it, then
//! reconnect and compare the settings. The Neuron updates first and both halves follow.

use super::{State, Tone};
use crate::device::{Port, loader};
use config_protocol::{LoaderState, LoaderStep, Maintenance, Request, Response};
use firmware_installer::{Package, Target, dygma::halves};
use neuron_loader::{Image, Stage};
use rune::{FileDialogOptions, FileHandle, Tx};
use semver::Version;
use std::sync::Arc;

/// Status polls while waiting for the key, about thirty seconds of round trips.
const POLLS: u32 = 3000;

#[derive(Clone)]
pub struct Firmware {
    pub name: String,
    pub image: Payload,
}

#[derive(Clone)]
pub enum Payload {
    Neuron(Arc<Image>),
    Halves(Arc<Vec<u8>>),
}

impl Payload {
    fn request(&self, step: LoaderStep) -> Request<'static> {
        match self {
            Self::Neuron(_) => Request::Loader(step),
            Self::Halves(_) => Request::Maintenance(Maintenance::UpdateHalves(step)),
        }
    }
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
    },
    Running {
        stage: Stage,
        done: usize,
        total: usize,
    },
    Halves {
        side: halves::Side,
        step: halves::Step,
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

    /// Downloads the Neuron firmware with the matching firmware for both halves.
    pub fn hosted_update(&mut self) {
        self.download_update(false);
    }

    pub fn hosted_halves(&mut self) {
        self.download_update(true);
    }

    fn download_update(&mut self, only_halves: bool) {
        let (Some(handle), Some(target)) = (self.handle.clone(), self.focus_target()) else {
            return;
        };
        if self.flash.busy() {
            return;
        }
        let id = self.id;
        self.firmware = None;
        self.next_halves = None;
        self.flash = Flash::Downloading;
        super::install::run(move || async move {
            let result = async {
                let halves = Arc::new(if only_halves {
                    Package::scanner_bytes(target).await?
                } else {
                    let package = Package::download(target).await?;
                    let (image, halves) = firmware_installer::dygma::images(&package, target)?;
                    return Ok((
                        Payload::Neuron(Arc::new(image.clone())),
                        Some(Arc::new(halves.to_vec())),
                    ));
                });
                if !halves::is_image(&halves) {
                    return Err("Invalid firmware for the halves.".to_string());
                }
                Ok((Payload::Halves(halves), None))
            }
            .await;
            handle.update(move |s, _| {
                if s.id != id || s.flash != Flash::Downloading {
                    return;
                }
                s.flash = Flash::Idle;
                if s.focus_target() != Some(target) {
                    return;
                }
                match result {
                    Ok((image, next)) => {
                        s.next_halves = next;
                        s.offer("Latest KeyHoarder firmware".into(), image);
                    }
                    Err(why) => s.flash = Flash::Failed(why),
                }
            });
        });
    }

    fn offer(&mut self, name: String, image: Payload) {
        self.firmware = Some(Firmware { name, image });
        self.flash = Flash::Confirm;
    }

    pub fn updating_halves(&self) -> bool {
        matches!(
            self.firmware,
            Some(Firmware {
                image: Payload::Halves(_),
                ..
            })
        )
    }

    /// Whether the left half is missing, so the right half has to confirm.
    pub fn confirm_on_right(&self) -> bool {
        self.updating_halves()
            && self
                .ready()
                .and_then(|kb| kb.sides.as_ref())
                .is_some_and(|sides| !sides[0].connected && sides[1].connected)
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
        self.next_halves = None;
        let image = match bytes {
            Ok(bytes) if halves::is_image(&bytes) => Ok(Payload::Halves(Arc::new(bytes))),
            Ok(bytes) => match self.focus_target() {
                Some(target) if !self.simulated() => {
                    firmware_installer::dygma::check_neuron(target, &bytes)
                }
                _ => Image::from_bin(&bytes).map_err(|fault| fault.text().to_owned()),
            }
            .map(|image| Payload::Neuron(Arc::new(image))),
            Err(e) => Err(format!("The image was not read: {e}")),
        };
        match image {
            Ok(image) => self.offer(name, image),
            Err(why) => {
                self.firmware = None;
                self.flash = Flash::Failed(why);
            }
        }
    }

    pub fn focus_target(&self) -> Option<Target> {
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
            self.next_halves = None;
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

    fn send_step(
        &mut self,
        step: LoaderStep,
        then: impl FnOnce(&mut State, Response<'_>) + Send + 'static,
    ) {
        if let Some(request) = self.firmware.as_ref().map(|f| f.image.request(step)) {
            self.send(&request, then);
        }
    }

    fn arm_flash(&mut self) {
        self.flash_before = self.baseline.clone();
        self.flash = Flash::Key;
        self.send_step(LoaderStep::Arm, |s, r| match r {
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
        self.send_step(LoaderStep::Status, move |s, r| match r {
            Response::Loader(LoaderState::Waiting) => s.poll_key(left - 1),
            Response::Loader(LoaderState::Confirmed) => s.enter_loader(),
            _ => s.fail_flash("Confirmation timed out. Nothing changed."),
        });
    }

    fn enter_loader(&mut self) {
        self.send_step(LoaderStep::Confirm, |s, r| match r {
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
            let result = match &firmware.image {
                Payload::Neuron(image) => loader::simulate(image, |_, _, _| {}),
                Payload::Halves(_) => Ok(()),
            };
            return self.flashed(result, true);
        }
        self.flash_target = Some(target);
        self.run_loader(true);
    }

    fn run_loader(&mut self, automatic: bool) {
        if let (Some(firmware), Some(handle), Some(target)) = (
            self.firmware.clone(),
            self.handle.clone(),
            self.flash_target,
        ) {
            self.flash = Flash::Entering;
            #[cfg(not(target_arch = "wasm32"))]
            loader::native::install(firmware.image, handle, target);
            #[cfg(target_arch = "wasm32")]
            loader::web::install(firmware.image, handle, target, automatic);
            #[cfg(not(target_arch = "wasm32"))]
            let _ = automatic;
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn choose_loader_port(&mut self) {
        if matches!(self.flash, Flash::Port { .. }) {
            self.run_loader(false);
        }
    }

    pub fn flash_progress(&mut self, stage: Stage, done: usize, total: usize) {
        self.flash = Flash::Running { stage, done, total };
    }

    pub fn halves_progress(&mut self, side: halves::Side, step: halves::Step) {
        self.flash = Flash::Halves { side, step };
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
        self.next_halves = None;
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
        let next = self.next_halves.take();
        if same && let Some(halves) = next {
            self.offer(
                "Neuron updated. Next, both halves.".into(),
                Payload::Halves(halves),
            );
        } else if same {
            self.notify(Tone::Good, "Firmware updated. Settings are unchanged.");
        } else {
            self.notify(
                Tone::Bad,
                "Firmware updated, but the settings differ from before. Restore a backup.",
            );
        }
    }
}
