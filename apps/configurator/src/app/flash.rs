//! Firmware updates: choose an image, confirm with a key press, install and verify it, then
//! reconnect and compare the settings. The installer chooses the component order.

use super::{Keyboard, State, Tone};
use crate::device::{Port, loader};
use config_protocol::{LoaderState, LoaderStep, Request, Response};
pub use firmware_installer::update::{Firmware, FirmwareStatus, Flash, Payload};
use firmware_installer::{
    Package, Target,
    update::{self, Badge, Stage, UpdateError},
    workflow,
};
use firmware_installer::{
    components,
    update::{Action, Summary},
};
use rune::{FileDialogOptions, FileHandle, Tx};

/// Status polls while waiting for the key, about thirty seconds of round trips.
const POLLS: u32 = 3000;

impl Keyboard {
    pub fn components(&self) -> Vec<components::Status> {
        self.layout.map_or_else(Vec::new, |board| {
            components::statuses(board, &self.device, self.sides, &self.releases)
        })
    }
}

async fn prepare_update(
    target: Target,
    installed: &str,
    sides: Option<[config_protocol::Side; 2]>,
    action: Action,
) -> Result<std::collections::VecDeque<Firmware>, String> {
    let mut files = update::prepare_update(target, installed, sides, action)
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
    for file in &mut files {
        if let Some(release) = file.expected() {
            file.name = if file.image.requires_recheck() {
                tr!(
                    "flash.check_both_halves_against_release_with_neuron",
                    release = file.name,
                    versions_controller = release
                )
            } else {
                tr!(
                    "flash.update_neuron_from_installed_to_release",
                    installed = installed,
                    release = file.name
                )
            };
        }
    }
    Ok(files)
}

impl State {
    pub fn update_review(&self) -> Option<update::Review<'_>> {
        let kb = self.ready()?;
        Some(update::review(
            self.live_target(),
            &kb.firmware_status,
            &kb.releases,
            kb.sides,
            self.simulated(),
        ))
    }

    pub fn available_update(&self) -> Option<String> {
        match self.update_review()?.badge? {
            Badge::Available(version) => {
                Some(tr!("flash.firmware_version_available", version = version))
            }
            Badge::Primary(version) => Some(tr!(
                "flash.neuron_firmware_version_available",
                version = version
            )),
            Badge::Remaining(version) => Some(tr!(
                "flash.firmware_version_available_for_the_halves",
                version = version
            )),
            Badge::Check(_) => None,
        }
    }

    pub fn check_firmware(&mut self) {
        if self.simulated() || !Package::hosted() {
            return;
        }
        let Some((method, artifact)) = self.ready().and_then(|kb| workflow::release(&kb.device))
        else {
            return;
        };
        let (Some(handle), Some(kb)) = (self.handle.clone(), self.kb.as_mut()) else {
            return;
        };
        if kb.firmware_status == FirmwareStatus::Checking {
            return;
        }
        kb.firmware_status = FirmwareStatus::Checking;
        kb.releases = Default::default();
        let id = self.id;
        super::install::run(move || async move {
            let versions = components::Versions::load(method.artifacts()).await;
            handle.update(move |s, _| {
                s.route(id, move |s| {
                    let Some(kb) = &mut s.kb else { return };
                    if kb.firmware_status == FirmwareStatus::Checking {
                        kb.firmware_status = match versions {
                            Ok(None) => FirmwareStatus::Unavailable,
                            Ok(Some(v)) => {
                                kb.releases = v;
                                kb.releases.get(artifact).map_or(
                                    FirmwareStatus::Failed,
                                    |version| {
                                        FirmwareStatus::compare(&kb.device.version, version.clone())
                                    },
                                )
                            }
                            Err(_) => FirmwareStatus::Failed,
                        };
                    }
                })
            });
        });
    }

    pub fn download_update(&mut self, action: Action) {
        if action == Action::Retry {
            return self.check_firmware();
        }
        let (Some(handle), Some(target)) = (self.handle.clone(), self.live_target()) else {
            return;
        };
        if self.flash.busy() {
            return;
        }
        let Some(kb) = self.ready() else { return };
        if self.update_review().and_then(|review| review.offer.action) != Some(action) {
            return;
        }
        let installed = kb.device.version.clone();
        let sides = kb.sides;
        let id = self.id;
        self.firmware = None;
        self.updates.clear();
        self.flash = Flash::Downloading;
        super::install::run(move || async move {
            let result = prepare_update(target, &installed, sides, action).await;
            handle.update(move |s, _| {
                if s.id != id || s.flash != Flash::Downloading {
                    return;
                }
                s.flash = Flash::Idle;
                if s.live_target() != Some(target) {
                    return;
                }
                let Some(kb) = s.ready() else { return };
                if kb.device.version != installed
                    || update::reports_changed(target, sides, kb.sides)
                {
                    s.notify(
                        Tone::Info,
                        tr!("flash.keyboard_connection_changed_check_again"),
                    );
                    return;
                }
                match result {
                    Ok(mut files) if !files.is_empty() => {
                        let first = files.pop_front().unwrap();
                        if first.refresh_needed(target, &kb.releases) {
                            s.check_firmware();
                        }
                        s.updates = files;
                        s.offer(first);
                    }
                    Ok(_) => {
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

    pub fn requires_recheck(&self) -> bool {
        self.firmware
            .as_ref()
            .is_some_and(|f| f.image.requires_recheck())
    }
    pub fn alternate_key(&self) -> bool {
        self.firmware
            .as_ref()
            .is_some_and(|f| f.image.alternate_key(self.ready().and_then(|kb| kb.sides)))
    }

    /// Asks for a firmware image to install.
    pub fn open_firmware(&mut self, tx: &mut Tx) {
        let Some(driver) = self
            .live_target()
            .and_then(|t| workflow::plan(t).live_update)
        else {
            return;
        };
        let options =
            FileDialogOptions::new().filter(tr!("flash.firmware_image"), driver.extensions());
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
        let Some(target) = self.live_target().filter(|_| !self.flash.busy()) else {
            return;
        };
        self.updates.clear();
        let file = match bytes {
            Ok(bytes) => update::local(target, self.simulated(), name, bytes),
            Err(e) => Err(tr!("flash.the_image_was_not_read_e", e = e)),
        };
        match file {
            Ok(file) => self.offer(file),
            Err(why) => {
                self.firmware = None;
                self.flash = Flash::Failed(why);
            }
        }
    }

    pub fn live_target(&self) -> Option<Target> {
        let kb = self.ready()?;
        workflow::connected(&kb.device, self.simulated())
            .filter(|&t| workflow::plan(t).live_update.is_some())
    }

    pub fn supports_flash(&self) -> bool {
        self.live_target().is_some()
    }

    pub fn flash_blocker(&self) -> Option<&'static str> {
        let kb = self.ready()?;
        let file = self.firmware.as_ref()?;
        file.blocker(
            self.live_target()?,
            &kb.device,
            &kb.firmware_status,
            kb.sides,
            &kb.releases,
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
            self.updates.clear();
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
        if !self.requires_recheck() {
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
        self.progress = Default::default();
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

    pub fn update_progress(&mut self, event: Flash) {
        self.progress.record(&event);
        self.flash = event;
    }
    pub fn flash_summary(&self) -> &'static str {
        match self
            .progress
            .summary(self.flash_target.or_else(|| self.live_target()))
        {
            Summary::Matched => tr!("flash.both_halves_already_matched_neither_was_rewritten"),
            Summary::Left => tr!("flash.left_half_updated_right_half_already_matched"),
            Summary::Right => tr!("flash.right_half_updated_left_half_already_matched"),
            Summary::Both => tr!("flash.both_halves_updated"),
            Summary::Updated => tr!("flash.firmware_updated"),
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
        self.updates.clear();
        self.notify(Tone::Bad, why);
    }

    /// Called when a keyboard finishes loading: closes an update by comparing its settings.
    pub(super) fn settle_flash(&mut self) {
        if self.flash != Flash::Restarting {
            return;
        }
        self.flash = Flash::Done;
        self.page = super::Page::Firmware;
        let same = self
            .flash_before
            .take()
            .is_some_and(|before| self.record().is_ok_and(|after| after == before));
        let next = self.updates.pop_front();
        if let Some(release) = self.firmware.as_ref().and_then(Firmware::expected)
            && (self.live_target() != self.flash_target
                || self
                    .ready()
                    .is_none_or(|kb| kb.device.version != release.to_string()))
        {
            return self.fail_flash(&tr!(
                "flash.expected_neuron_release_controller_after_restart_reconnect",
                release_controller = release
            ));
        }
        if same && let Some(mut next) = next {
            next.name = tr!("flash.neuron_updated_halves_name", halves_name = next.name);
            self.offer(next);
        } else if same {
            self.notify(
                Tone::Good,
                tr!(
                    "flash.summary_settings_are_unchanged",
                    summary = self.flash_summary()
                ),
            );
        } else {
            self.updates.clear();
            self.notify(
                Tone::Bad,
                tr!("flash.the_settings_differ_from_before_the_update"),
            );
        }
    }
}
