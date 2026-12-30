//! Firmware updates: choose an image, confirm with a key press, install and verify it, then
//! reconnect and compare the settings. The installer chooses the component order.

use super::{Keyboard, State, Tone};
use crate::device::{Port, loader};
use config_protocol::{LoaderState, LoaderStep, Request, Response};
pub use firmware_installer::update::{Firmware, FirmwareStatus, Flash, HalvesStatus, Payload};
use firmware_installer::{
    Hosted, Package, Target,
    update::{self, Stage, UpdateError, halves, halves_status},
    workflow,
};
use rune::{FileDialogOptions, FileHandle, Tx};
use semver::Version;

/// Status polls while waiting for the key, about thirty seconds of round trips.
const POLLS: u32 = 3000;

impl Keyboard {
    pub fn scanner_versions(&self) -> [Option<Version>; 2] {
        update::scanner_versions(self.sides)
    }

    pub fn halves_status(&self) -> Option<HalvesStatus> {
        Some(halves_status(
            &self.scanner_versions(),
            self.scanner_release.as_ref()?,
        ))
    }
}

async fn prepare_update(
    target: Target,
    installed: &str,
    scanners: &[Option<Version>; 2],
    only_halves: bool,
) -> Result<(Option<Firmware>, Option<Firmware>), String> {
    let (mut controller, mut scanners) =
        update::prepare_update(target, installed, scanners, only_halves)
            .await
            .map_err(|e| match e {
                UpdateError::Version(version) => tr!(
                    "flash.this_release_requires_neuron_versions_controller_your",
                    versions_controller = version,
                    installed = installed
                ),
                UpdateError::Missing => tr!("flash.missing_firmware_for_the_halves").into(),
                UpdateError::Newer => tr!("flash.a_half_has_newer_firmware_both_halves").into(),
                UpdateError::Unverified => {
                    tr!("flash.couldn_t_verify_the_available_versions_refresh").into()
                }
                UpdateError::Validation(error) => error,
            })?;
    if let Some(file) = &mut controller {
        file.name = tr!(
            "flash.update_neuron_from_installed_to_release",
            installed = installed,
            release = file.name
        );
    }
    if let Some(file) = &mut scanners
        && let Some(versions) = &file.release
    {
        file.name = tr!(
            "flash.check_both_halves_against_release_with_neuron",
            release = file.name,
            versions_controller = versions.controller
        );
    }
    Ok((controller, scanners))
}

impl State {
    pub fn available_update(&self) -> Option<String> {
        let kb = self.ready()?;
        match &kb.firmware_status {
            FirmwareStatus::Update(version) if kb.scanner_release.is_some() => Some(tr!(
                "flash.neuron_firmware_version_available",
                version = version
            )),
            FirmwareStatus::Update(version) => {
                Some(tr!("flash.firmware_version_available", version = version))
            }
            FirmwareStatus::Current if kb.halves_status() == Some(HalvesStatus::Older) => {
                Some(tr!(
                    "flash.firmware_version_available_for_the_halves",
                    version = kb.scanner_release.as_ref()?
                ))
            }
            _ => None,
        }
    }

    pub fn check_firmware(&mut self) {
        if self.simulated() || !Package::hosted() {
            return;
        }
        let Some(target) = self.live_target().or_else(|| self.inspected_target()) else {
            return;
        };
        let (Some(handle), Some(kb)) = (self.handle.clone(), self.kb.as_mut()) else {
            return;
        };
        if kb.firmware_status == FirmwareStatus::Checking {
            return;
        }
        kb.firmware_status = FirmwareStatus::Checking;
        kb.scanner_release = None;
        let id = self.id;
        super::install::run(move || async move {
            let versions = Hosted::load(target)
                .await
                .and_then(|hosted| hosted.versions());
            handle.update(move |s, _| {
                s.route(id, move |s| {
                    let Some(kb) = &mut s.kb else { return };
                    if kb.firmware_status == FirmwareStatus::Checking {
                        kb.firmware_status = match versions {
                            Ok(None) => FirmwareStatus::Unavailable,
                            Ok(Some(v)) => {
                                kb.scanner_release = v.scanner;
                                FirmwareStatus::compare(&kb.device.version, v.controller)
                            }
                            Err(_) => FirmwareStatus::Failed,
                        };
                    }
                })
            });
        });
    }

    pub fn hosted_update(&mut self) {
        self.download_update(false);
    }

    pub fn hosted_halves(&mut self) {
        self.download_update(true);
    }

    fn download_update(&mut self, only_halves: bool) {
        let (Some(handle), Some(target)) = (self.handle.clone(), self.live_target()) else {
            return;
        };
        if self.flash.busy() {
            return;
        }
        let Some(kb) = self.ready() else { return };
        if only_halves && kb.firmware_status != FirmwareStatus::Current {
            return;
        }
        let installed = kb.device.version.clone();
        let scanners = kb.scanner_versions();
        let id = self.id;
        self.firmware = None;
        self.next_halves = None;
        self.flash = Flash::Downloading;
        super::install::run(move || async move {
            let result = prepare_update(target, &installed, &scanners, only_halves).await;
            handle.update(move |s, _| {
                if s.id != id || s.flash != Flash::Downloading {
                    return;
                }
                s.flash = Flash::Idle;
                if s.live_target() != Some(target) {
                    return;
                }
                let Some(kb) = s.ready() else { return };
                if kb.device.version != installed || kb.scanner_versions() != scanners {
                    s.notify(
                        Tone::Info,
                        tr!("flash.keyboard_connection_changed_check_again"),
                    );
                    return;
                }
                match result {
                    Ok((Some(controller), halves)) => {
                        s.next_halves = halves;
                        s.offer(controller);
                    }
                    Ok((None, Some(halves))) => {
                        if halves
                            .release
                            .as_ref()
                            .is_some_and(|versions| versions.scanner != kb.scanner_release)
                        {
                            s.check_firmware();
                        }
                        s.offer(halves);
                    }
                    Ok((None, None)) => {
                        s.check_firmware();
                        s.notify(Tone::Good, tr!("flash.no_firmware_changes_needed"));
                    }
                    Err(why) => {
                        s.check_firmware();
                        s.flash = Flash::Failed(why);
                    }
                }
            });
        });
    }

    fn offer(&mut self, firmware: Firmware) {
        self.install.risk_accepted = false;
        self.firmware = Some(firmware);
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
        let options = FileDialogOptions::new().filter(tr!("flash.firmware_image"), &["bin"]);
        let id = self.id;
        tx.pick_file(options, move |s: &mut State, file, _| match file {
            _ if s.id != id => (),
            Ok(Some(file)) => s.read_firmware(file),
            Ok(None) => {}
            Err(e) => s.notify(Tone::Bad, tr!("backup.no_file_dialog_e", e = e)),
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
        if self.flash.busy() || (self.ready().is_some() && !self.supports_flash()) {
            return;
        }
        self.next_halves = None;
        let image = match bytes {
            Ok(bytes) => Payload::validate(bytes, self.live_target().filter(|_| !self.simulated())),
            Err(e) => Err(tr!("flash.the_image_was_not_read_e", e = e)),
        };
        match image {
            Ok(image) => self.offer(Firmware {
                name,
                image,
                release: None,
            }),
            Err(why) => {
                self.firmware = None;
                self.flash = Flash::Failed(why);
            }
        }
    }

    pub fn live_target(&self) -> Option<Target> {
        let kb = self.ready()?;
        workflow::connected(&kb.device, self.simulated()).filter(|&t| workflow::plan(t).live_update)
    }

    pub fn supports_flash(&self) -> bool {
        self.live_target().is_some()
    }

    pub fn flash_blocker(&self) -> Option<&'static str> {
        let kb = self.ready()?;
        let file = self.firmware.as_ref()?;
        update::blocker(
            file,
            &kb.device,
            &kb.firmware_status,
            kb.sides,
            kb.scanner_release.as_ref(),
        )
        .map(|reason| match reason {
            update::Blocker::ControllerCurrent => {
                tr!("flash.the_neuron_no_longer_needs_this_update")
            }
            update::Blocker::CheckingVersion => {
                tr!("flash.checking_the_installed_neuron_version")
            }
            update::Blocker::ControllerFirst => {
                tr!("flash.update_the_neuron_before_updating_the_halves")
            }
            update::Blocker::IncompatibleController => {
                tr!("flash.the_neuron_must_match_the_current_release")
            }
            update::Blocker::CableRequired => {
                tr!("flash.connect_both_halves_by_cable_before_checking")
            }
            update::Blocker::ReleaseChanged => {
                tr!("flash.the_downloaded_firmware_no_longer_matches_cancel")
            }
            update::Blocker::ScannersCurrent => {
                tr!("flash.both_halves_are_already_up_to_date")
            }
            update::Blocker::NewerScanner => {
                tr!("flash.a_half_has_newer_firmware_both_halves_will")
            }
        })
    }

    pub fn can_flash(&self) -> bool {
        self.risk_cleared()
            && self.firmware.is_some()
            && self.flash_blocker().is_none()
            && !self.flash.busy()
            && self.supports_flash()
            && !self.saving
            && !self.discarding
            && self.ready().is_some_and(|kb| !kb.dirty)
    }

    pub fn cancel_flash(&mut self) {
        self.install.risk_accepted = false;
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
                let result = update::check_before_restart().await;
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
        if !self.updating_halves() {
            return self.request_key();
        }
        self.flash = Flash::CheckingController;
        self.send(&Request::Describe, |s, reply| {
            if s.flash != Flash::CheckingController {
                return;
            }
            let Response::Description(description) = reply else {
                return s.fail_flash(tr!("flash.couldn_t_verify_the_neuron_both_halves"));
            };
            let device = config_client::Device::from(description);
            if s.ready().is_none_or(|kb| kb.device != device) {
                return s.fail_flash(tr!("flash.the_neuron_changed_reconnect_and_check_again"));
            }
            s.flash = Flash::Confirm;
            if s.can_flash() {
                s.request_key();
            }
        });
    }

    fn request_key(&mut self) {
        self.half_steps = [None; 2];
        self.flash_before = self.baseline.clone();
        self.flash = Flash::Key;
        self.send_step(LoaderStep::Arm, |s, r| match r {
            Response::Loader(LoaderState::Waiting) => s.poll_key(POLLS),
            Response::Loader(LoaderState::Confirmed) => s.enter_loader(),
            _ => s.fail_flash(tr!("flash.this_keyboard_couldn_t_start_the_update")),
        });
    }

    fn poll_key(&mut self, left: u32) {
        if self.flash != Flash::Key {
            return;
        }
        if left == 0 {
            return self.fail_flash(tr!("flash.confirmation_timed_out_nothing_changed"));
        }
        self.send_step(LoaderStep::Status, move |s, r| match r {
            Response::Loader(LoaderState::Waiting) => s.poll_key(left - 1),
            Response::Loader(LoaderState::Confirmed) => s.enter_loader(),
            _ => s.fail_flash(tr!("flash.confirmation_timed_out_nothing_changed")),
        });
    }

    fn enter_loader(&mut self) {
        if let Some(why) = self.flash_blocker() {
            return self.fail_flash(why);
        }
        self.send_step(LoaderStep::Confirm, |s, r| match r {
            Response::Loader(LoaderState::Entering) => s.entered_loader(),
            _ => s.fail_flash(tr!("flash.the_keyboard_didn_t_restart_nothing_changed")),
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
        let Some(target) = self.live_target() else {
            return self.fail_flash(tr!("flash.the_keyboard_no_longer_matches_the_loader"));
        };
        self.close();
        self.link = super::Link::Idle;
        self.page = super::Page::Firmware;
        self.flash_target = Some(target);
        if simulated {
            let result = firmware.image.simulate();
            return self.flashed(result, true);
        }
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
        self.half_steps[usize::from(side == halves::Side::Right)] = Some(step);
        self.flash = Flash::Halves { side, step };
    }

    pub fn flash_summary(&self) -> &'static str {
        use halves::Step::{Current, Updated};
        match self.half_steps {
            [Some(Current), Some(Current)] => {
                tr!("flash.both_halves_already_matched_neither_was_rewritten")
            }
            [Some(Updated), Some(Current)] => {
                tr!("flash.left_half_updated_right_half_already_matched")
            }
            [Some(Current), Some(Updated)] => {
                tr!("flash.right_half_updated_left_half_already_matched")
            }
            [Some(Updated), Some(Updated)] => tr!("flash.both_halves_updated"),
            _ => tr!("flash.firmware_updated"),
        }
    }

    /// The install ended. On success the keyboard restarts and is connected again.
    pub fn flashed(&mut self, result: Result<(), String>, simulated: bool) {
        match result {
            Err(why) => self.fail_flash(&why),
            Ok(()) => {
                self.flash = Flash::Restarting;
                if simulated {
                    if let Some(board) = self
                        .flash_target
                        .map(|t| t.keyboard)
                        .or_else(|| self.ready()?.layout)
                    {
                        self.connect_virtual(board);
                    }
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
        if let Some(release) = self
            .firmware
            .as_ref()
            .and_then(|file| file.release.as_ref())
            && (self.live_target() != self.flash_target
                || self
                    .ready()
                    .is_none_or(|kb| kb.device.version != release.controller.to_string()))
        {
            return self.fail_flash(&tr!(
                "flash.expected_neuron_release_controller_after_restart_reconnect",
                release_controller = release.controller
            ));
        }
        if same && let Some(mut halves) = next {
            halves.name = tr!(
                "flash.neuron_updated_halves_name",
                halves_name = halves.name
            );
            self.offer(halves);
        } else if same {
            self.notify(
                Tone::Good,
                tr!(
                    "flash.summary_settings_are_unchanged",
                    summary = self.flash_summary()
                ),
            );
        } else {
            self.notify(
                Tone::Bad,
                tr!("flash.the_settings_differ_from_before_the_update"),
            );
        }
    }
}
