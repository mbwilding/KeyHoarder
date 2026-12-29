mod nice_nano;
use super::{Flash, Page, State};
use firmware_installer::{
    Driver, Package, Target, dfu,
    dygma::{
        Step,
        stock::{self, Failure},
    },
    restore::{Pending, Phase},
};
use rune::{AppHandle, FileDialogOptions, Tx};
use std::sync::Arc;
#[cfg(target_arch = "wasm32")]
pub(super) fn run<F: Future<Output = ()> + 'static>(task: impl FnOnce() -> F + 'static) {
    wasm_bindgen_futures::spawn_local(task());
}
#[cfg(not(target_arch = "wasm32"))]
use {crate::device::native as transport, firmware_installer::dfu::native as usb};
#[cfg(target_arch = "wasm32")]
use {crate::device::web as transport, firmware_installer::dfu::web as usb};

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn run<F: Future<Output = ()> + 'static>(task: impl FnOnce() -> F + Send + 'static) {
    std::thread::spawn(move || pollster::block_on(task()));
}

#[cfg(target_arch = "wasm32")]
mod session {
    use super::Pending;
    const SESSION: &str = "keyhoarder.install";
    pub(super) fn storage_error() -> &'static str {
        tr!("install.storage_web")
    }

    fn storage() -> Result<web_sys::Storage, String> {
        web_sys::window()
            .and_then(|w| w.session_storage().ok().flatten())
            .ok_or_else(|| storage_error().into())
    }

    pub(super) fn store(json: String) -> Result<(), String> {
        storage()?
            .set_item(SESSION, &json)
            .map_err(|_| storage_error().into())
    }

    pub(super) fn read() -> Option<Pending> {
        Pending::decode(&storage().ok()?.get_item(SESSION).ok()??)
    }

    pub(super) fn clear() {
        if let Ok(store) = storage() {
            let _ = store.remove_item(SESSION);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod session {
    use super::Pending;
    use std::sync::Mutex;

    pub(super) fn storage_error() -> &'static str {
        tr!("install.storage_desktop")
    }
    static PENDING: Mutex<Option<String>> = Mutex::new(None);
    pub(super) fn store(json: String) -> Result<(), String> {
        *PENDING.lock().map_err(|_| storage_error())? = Some(json);
        Ok(())
    }
    pub(super) fn read() -> Option<Pending> {
        Pending::decode(PENDING.lock().ok()?.as_deref()?)
    }
    pub(super) fn clear() {
        if let Ok(mut pending) = PENDING.lock() {
            *pending = None
        }
    }
}
use session::{clear, read, storage_error};

fn checkpoint(pending: &Pending) -> Result<(), String> {
    session::store(serde_json::to_string(pending).map_err(|_| storage_error())?)?;
    if read().as_ref() != Some(pending) {
        return Err(tr!("install.could_not_verify_the_temporary_restore_data").into());
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Install {
    pub target: Option<Target>,
    pub nano: Option<nice_nano::Update>,
    pub stage: Stage,
    package: Option<Arc<Package>>,
    pub source: Option<String>,
    pub resume: bool,
    pub uf2_saved: bool,
    pub risk_accepted: bool,
    controller: Option<Vec<u8>>,
    request: usize,
}

#[derive(Default)]
pub(crate) enum Stage {
    #[default]
    Start,
    Source(Option<String>),
    Fetching,
    Progress(Step),
    Loader(Option<String>),
    Programming,
    Reconnecting,
    Restoring,
    Reconnect(Option<String>),
    Stopped(String),
    Recovery(String),
    Dfu(dfu::Step, usize, usize),
    Confirm(Arc<dfu::Inspection>),
    Done(Option<String>),
}

fn dfu_progress(handle: AppHandle<State>) -> impl FnMut(dfu::Step, usize, usize) {
    move |step, done, total| {
        handle.update(move |s, _| s.install.stage = Stage::Dfu(step, done, total))
    }
}

impl State {
    pub fn dfu_target(&self) -> Option<Target> {
        let kb = self.ready()?;
        firmware_installer::targets().find(|target| {
            target.profile.driver == Driver::Stm32Dfu
                && !self.simulated()
                && target.keyboard.vendor == kb.device.vendor
                && target.keyboard.model == kb.device.model
                && target.firmware.board == kb.device.board
        })
    }

    pub fn open_dfu(&mut self) {
        let Some(target) = self.dfu_target() else {
            return;
        };
        if self.flash.busy()
            || self.saving
            || self.discarding
            || self.ready().is_some_and(|kb| kb.dirty)
        {
            return;
        }
        self.close();
        self.link = super::Link::Idle;
        self.go(Page::Firmware);
        self.select_install(target, false);
    }

    pub fn experimental_firmware(&self) -> bool {
        if let Some(kb) = self.ready() {
            kb.layout.is_some_and(|board| board.experimental)
        } else {
            self.install
                .target
                .is_some_and(|target| target.keyboard.experimental)
        }
    }

    pub fn needs_acknowledgement(&self) -> bool {
        self.install.nano.is_some()
            || self.experimental_firmware()
            || match &self.install.stage {
                Stage::Confirm(data) => !data.is_update(),
                Stage::Start | Stage::Stopped(_) => self
                    .install
                    .target
                    .is_some_and(|t| t.profile.driver != Driver::Stm32Dfu),
                Stage::Loader(_) => true,
                _ => false,
            }
    }

    pub fn risk_cleared(&self) -> bool {
        !self.needs_acknowledgement() || self.install.risk_accepted
    }

    pub fn select_install(&mut self, target: Target, resume: bool) {
        self.install = Install {
            target: Some(target),
            stage: Stage::Source(None),
            request: super::manager::next_id(),
            resume,
            ..Install::default()
        };
    }

    fn accept_package(&mut self, package: Package, source: String) {
        if self.install.resume && !read().is_some_and(|p| p.matches(&package)) {
            self.install.stage = Stage::Source(Some(
                tr!("install.choose_the_same_firmware_files_used_for").into(),
            ));
            self.install.controller = None;
            self.install.source = None;
            return;
        }
        self.install.risk_accepted = false;
        self.install.uf2_saved =
            package.local() && package.target().profile.driver == Driver::FocusUf2;
        self.install.package = Some(Arc::new(package));
        self.install.source = Some(source);
        self.install.stage = if self.install.resume {
            Stage::Loader(None)
        } else {
            Stage::Start
        };
    }

    pub fn download_package(&mut self) {
        let (Some(handle), Some(target)) = (self.handle.clone(), self.install.target) else {
            return;
        };
        let id = self.install.request;
        self.install.stage = Stage::Fetching;
        self.install.controller = None;
        self.install.source = None;
        run(move || async move {
            let result = Package::download(target).await;
            handle.update(move |s, _| {
                if s.install.request != id
                    || s.page != Page::Firmware
                    || !matches!(s.install.stage, Stage::Fetching)
                {
                    return;
                }
                match result {
                    Ok(package) => s.accept_package(package, tr!("install.latest_firmware").into()),
                    Err(why) => s.install.stage = Stage::Source(Some(why)),
                }
            });
        });
    }

    pub fn resuming_hosted(&self) -> bool {
        self.install.resume && read().is_some_and(|p| !p.needs_files())
    }

    pub fn picking_scanner(&self) -> bool {
        self.install.controller.is_some()
    }

    fn accept_part(&mut self, target: Target, name: String, bytes: Vec<u8>) -> Result<(), String> {
        let (controller, scanner, source) =
            if let Some(controller) = self.install.controller.as_ref() {
                firmware_installer::dygma::focus::validate_scanner(
                    &bytes,
                    target.profile.driver == Driver::FocusUf2,
                )?;
                (
                    controller.clone(),
                    Some(bytes),
                    format!(
                        "{} + {name}",
                        self.install.source.as_deref().unwrap_or_default()
                    ),
                )
            } else if target.profile.scanner_artifact.is_some() {
                if target.profile.driver == Driver::FocusUf2 {
                    firmware_installer::dygma::uf2::validate(target, &bytes)?;
                } else {
                    firmware_installer::dygma::check_neuron(target, &bytes)?;
                }
                self.install.controller = Some(bytes);
                self.install.source = Some(name);
                self.install.stage = Stage::Source(None);
                return Ok(());
            } else {
                (bytes, None, name)
            };
        let package = Package::from_files(target, controller, scanner)?;
        self.install.controller = None;
        self.accept_package(package, source);
        Ok(())
    }

    pub fn save_uf2(&mut self, tx: &mut Tx) {
        let (Some(handle), Some(target), Some(package)) = (
            self.handle.clone(),
            self.install.target,
            self.install.package.clone(),
        ) else {
            return;
        };
        if self.flash.busy() || target.profile.driver != Driver::FocusUf2 || !self.risk_cleared() {
            return;
        }
        let id = self.install.request;
        let mut options = FileDialogOptions::new().filter(tr!("install.wired_neuron"), &["uf2"]);
        options.file_name = Some(firmware_installer::filename(target.firmware.artifact));
        tx.pick_save_file(options, move |s: &mut State, file, _| {
            if s.install.request != id || s.flash.busy() || !s.risk_cleared() {
                return;
            }
            let file = match file {
                Ok(Some(file)) if file.name().to_ascii_lowercase().ends_with(".uf2") => file,
                Ok(None) => return,
                _ => return s.notify(super::Tone::Bad, tr!("install.choose_a_file_ending_in_uf2")),
            };
            let Ok(firmware_installer::Payload::Wired { uf2, .. }) = package.payload(target) else {
                return;
            };
            let bytes = uf2.clone();
            s.flash = Flash::Downloading;
            run(move || async move {
                let result = file.write(&bytes).await;
                handle.update(move |s, _| {
                    if s.install.request != id {
                        return;
                    }
                    s.flash = Flash::Idle;
                    match result {
                        Ok(()) => s.install.uf2_saved = true,
                        Err(e) => s.notify(
                            super::Tone::Bad,
                            tr!("install.could_not_save_the_neuron_uf2_e", e = e),
                        ),
                    }
                });
            });
        });
    }

    pub fn choose_part(&mut self, tx: &mut Tx) {
        let (Some(handle), Some(target)) = (self.handle.clone(), self.install.target) else {
            return;
        };
        let id = self.install.request;
        let ext = if target.profile.driver == Driver::FocusUf2 && !self.picking_scanner() {
            "uf2"
        } else {
            "bin"
        };
        let options = FileDialogOptions::new().filter(tr!("install.firmware_file"), &[ext]);
        tx.pick_file(options, move |s: &mut State, file, _| match file {
            Ok(Some(file)) if s.install.request == id => {
                s.install.stage = Stage::Fetching;
                run(move || async move {
                    let name = file.name().to_owned();
                    let result = file
                        .read()
                        .await
                        .map_err(|_| tr!("install.could_not_read_this_firmware_file").to_string());
                    handle.update(move |s, _| {
                        if s.install.request != id || !matches!(s.install.stage, Stage::Fetching) {
                            return;
                        }
                        if let Err(why) =
                            result.and_then(|bytes| s.accept_part(target, name, bytes))
                        {
                            s.install.stage = Stage::Source(Some(why));
                        }
                    });
                });
            }
            Err(_) if s.install.request == id => {
                s.install.stage =
                    Stage::Source(Some(tr!("install.could_not_open_the_file_chooser").into()))
            }
            _ => {}
        });
    }

    #[cfg(target_arch = "wasm32")]
    pub fn resume_install(&mut self) {
        let Some(pending) = read() else {
            clear();
            return;
        };
        self.page = Page::Firmware;
        self.install.target = pending.target();
        self.install.stage = match pending.phase {
            Phase::Scanners => {
                clear();
                Stage::Recovery(tr!("install.the_scanner_update_was_interrupted_check_both").into())
            }
            Phase::Loader => {
                if let Some(target) = self.install.target {
                    self.select_install(target, true);
                    if Package::hosted() && !pending.needs_files() {
                        self.download_package();
                    }
                }
                return;
            }
            Phase::Programming => {
                clear();
                Stage::Recovery(
                    tr!("install.controller_installation_was_interrupted_check_the_loader").into(),
                )
            }
            Phase::Restore => Stage::Reconnect(None),
        };
    }

    pub fn cancel_install(&mut self) {
        clear();
        self.install = Install::default();
    }

    fn install_result(&mut self, state: Stage) {
        if matches!(state, Stage::Stopped(_) | Stage::Recovery(_)) {
            clear();
        }
        self.flash = Flash::Idle;
        if matches!(
            state,
            Stage::Stopped(_) | Stage::Loader(Some(_)) | Stage::Confirm(_)
        ) {
            self.install.risk_accepted = false;
        }
        self.install.stage = state;
    }

    pub fn connect_installed(&mut self) {
        let (Some(handle), Some(target), Stage::Done(_)) = (
            self.handle.clone(),
            self.install.target,
            &self.install.stage,
        ) else {
            return;
        };
        if self.flash.busy() {
            return;
        }
        self.flash = Flash::Restarting;
        let request = self.install.request;
        run(move || async move {
            let result = transport::choose_installed(target.usb()).await;
            handle.update(move |s, _| {
                if s.install.request != request {
                    return;
                }
                s.flash = Flash::Idle;
                match result {
                    Ok(found) => {
                        if !s.manager.found.contains(&found) {
                            s.manager.found.push(found.clone());
                        }
                        s.go(Page::Layout);
                        s.open_found(&found, true);
                    }
                    Err(why) => s.install.stage = Stage::Done(Some(why)),
                }
            });
        });
    }

    pub fn install_stock(&mut self) {
        self.continue_install(false);
    }

    fn continue_install(&mut self, automatic: bool) {
        if self.flash.busy() || self.ready().is_some() {
            return;
        }
        let (Some(handle), Some(target)) = (self.handle.clone(), self.install.target) else {
            return;
        };
        if matches!(self.install.stage, Stage::Reconnect(_)) {
            let Some(pending) =
                read().filter(|p| p.target() == Some(target) && p.phase == Phase::Restore)
            else {
                return self.install_result(Stage::Recovery(storage_error().into()));
            };
            self.flash = Flash::Entering;
            self.install.stage = Stage::Reconnecting;
            transport::restore_settings(handle, pending, true);
            return;
        }
        if !self.risk_cleared() {
            return;
        }
        let Some(package) = self.install.package.clone() else {
            return;
        };
        self.flash = Flash::Entering;
        match &self.install.stage {
            Stage::Start | Stage::Stopped(_) if target.profile.driver == Driver::FocusUf2 => {
                if !self.install.uf2_saved {
                    self.flash = Flash::Idle;
                    return;
                }
                self.install.stage = Stage::Progress(Step::Checking);
                run(move || async move {
                    let show = handle.clone();
                    let next = if let Ok(firmware_installer::Payload::Wired { scanner, .. }) =
                        package.payload(target)
                    {
                        match stock::wired(scanner, move |step| {
                            show.update(move |s, _| s.install.stage = Stage::Progress(step))
                        })
                        .await
                        {
                            Ok(warning) => Stage::Done(warning),
                            Err(why) => why.into(),
                        }
                    } else {
                        Stage::Stopped(
                            tr!("install.choose_the_matching_wired_neuron_and_scanner").into(),
                        )
                    };
                    handle.update(move |s, _| s.install_result(next));
                });
            }
            Stage::Start | Stage::Stopped(_) if target.profile.driver == Driver::Stm32Dfu => {
                self.install.stage = Stage::Dfu(dfu::Step::Identify, 0, 0);
                run(move || async move {
                    let next = match usb::inspect(target, dfu_progress(handle.clone())).await {
                        Ok(data) => Stage::Confirm(Arc::new(data)),
                        Err(why) => Stage::Stopped(why),
                    };
                    handle.update(move |s, _| s.install_result(next));
                });
            }
            Stage::Confirm(inspection) => {
                let inspection = inspection.clone();
                self.install.stage = Stage::Dfu(dfu::Step::Compare, 0, 0);
                run(move || async move {
                    let next =
                        match usb::install(&package, &inspection, dfu_progress(handle.clone()))
                            .await
                        {
                            Ok(()) => Stage::Done(None),
                            Err(why) => Stage::Recovery(why),
                        };
                    handle.update(move |s, _| s.install_result(next));
                });
            }
            Stage::Start | Stage::Stopped(_) => {
                self.install.stage = Stage::Progress(Step::Checking);
                run(move || async move {
                    let show = handle.clone();
                    let result = stock::scanners(
                        &package,
                        target,
                        move |step| {
                            show.update(move |s, _| s.install.stage = Stage::Progress(step))
                        },
                        checkpoint,
                    )
                    .await;
                    let next = match result {
                        Ok(note) => Stage::Loader(note),
                        Err(why) => why.into(),
                    };
                    handle.update(move |s, _| {
                        let verified = matches!(next, Stage::Loader(None));
                        s.install_result(next);
                        if verified {
                            s.continue_install(true);
                        }
                    });
                });
            }
            Stage::Loader(_) => {
                let Some(mut pending) =
                    read().filter(|p| p.target() == Some(target) && p.phase == Phase::Loader)
                else {
                    return self.install_result(Stage::Recovery(storage_error().into()));
                };
                self.install.stage = Stage::Programming;
                run(move || async move {
                    let show = handle.clone();
                    let result = stock::controller(
                        automatic,
                        &package,
                        &mut pending,
                        move |stage, done, total| {
                            show.update(move |s, _| s.flash_progress(stage, done, total))
                        },
                        checkpoint,
                    )
                    .await;
                    if let Err(why) = result {
                        return handle.update(move |s, _| s.install_result(why.into()));
                    }
                    handle.update(|s, _| s.install.stage = Stage::Reconnecting);
                    transport::restore_settings(handle, pending, false);
                });
            }
            _ => self.flash = Flash::Idle,
        }
    }
}

impl From<Failure> for Stage {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Permission => Self::Loader(None),
            Failure::Stopped(e) => Self::Stopped(e),
            Failure::RetryChooser(e) => Self::Loader(Some(e)),
            Failure::Recovery(e) => Self::Recovery(e),
        }
    }
}
