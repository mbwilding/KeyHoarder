use super::{Flash, Page, State};
use firmware_installer::{
    Driver, Package, Target, dfu,
    dygma::{
        Backup, Step,
        web::{self, Failure},
    },
    restore::{Pending, Phase},
};
use rune::{AppHandle, FileDialogOptions, Tx};
use std::sync::Arc;
use wasm_bindgen_futures::spawn_local;

const SESSION: &str = "keyhoarder.install";
const STORAGE_ERROR: &str = "Cannot keep the converted settings in this tab. Enable session storage or use the original backup for manual restore.";

fn storage() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .and_then(|w| w.session_storage().ok().flatten())
        .ok_or_else(|| STORAGE_ERROR.into())
}

fn checkpoint(pending: &Pending) -> Result<(), String> {
    let store = storage()?;
    let json = serde_json::to_string(pending).map_err(|_| STORAGE_ERROR)?;
    store.set_item(SESSION, &json).map_err(|_| STORAGE_ERROR)?;
    if store.get_item(SESSION).ok().flatten() != Some(json) {
        return Err(STORAGE_ERROR.into());
    }
    Ok(())
}

fn read() -> Option<Pending> {
    Pending::decode(&storage().ok()?.get_item(SESSION).ok()??)
}

fn clear() {
    if let Ok(store) = storage() {
        let _ = store.remove_item(SESSION);
    }
}

#[derive(Default)]
pub(crate) struct Install {
    pub target: Option<Target>,
    pub stage: Stage,
    package: Option<Arc<Package>>,
}

#[derive(Default)]
pub(crate) enum Stage {
    #[default]
    Start,
    Fetching {
        resume: bool,
    },
    Unavailable {
        resume: bool,
        why: String,
    },
    Ready(Arc<Backup>, Option<String>),
    Progress(Step),
    Loader(Option<String>),
    Programming,
    Reconnecting,
    Restoring,
    Reconnect(Option<String>),
    Stopped(String),
    Recovery(String),
    Dfu(dfu::Step, usize, usize),
    Download(Arc<dfu::Backup>, Option<String>),
    Confirm(Arc<dfu::Backup>),
    Done,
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

    pub fn select_install(&mut self, target: Target, resume: bool) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let id = self.id;
        self.install = Install {
            target: Some(target),
            stage: Stage::Fetching { resume },
            package: None,
        };
        spawn_local(async move {
            let result = Package::download(target).await;
            handle.update(move |s, _| {
                if s.id != id
                    || s.page != Page::Firmware
                    || s.install.target != Some(target)
                    || !matches!(s.install.stage, Stage::Fetching { .. })
                {
                    return;
                }
                s.install.stage = match result {
                    Err(why) => Stage::Unavailable { resume, why },
                    Ok(package) => {
                        s.install.package = Some(Arc::new(package));
                        if resume {
                            Stage::Loader(None)
                        } else {
                            Stage::Start
                        }
                    }
                };
            });
        });
    }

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
                Stage::Recovery(
                    "The scanner update was interrupted. Check both halves before proceeding."
                        .into(),
                )
            }
            Phase::Loader if pending.same_bundle() => {
                if let Some(target) = self.install.target {
                    self.select_install(target, true);
                }
                return;
            }
            Phase::Loader | Phase::Programming => {
                clear();
                Stage::Recovery("Controller installation was interrupted or the firmware package changed. Check the loader before recovery.".into())
            }
            Phase::Restore => Stage::Reconnect(None),
        };
    }

    pub fn cancel_install(&mut self) {
        clear();
        self.install = Install::default();
    }

    pub fn pick_bazecor(&mut self, tx: &mut Tx) {
        let (Some(handle), Some(target)) = (self.handle.clone(), self.install.target) else {
            return;
        };
        let id = self.id;
        let options = FileDialogOptions::new().filter("Bazecor backup", &["json"]);
        tx.pick_file(options, move |s: &mut State, file, _| match file {
            Ok(Some(file)) => spawn_local(async move {
                let result = file
                    .read()
                    .await
                    .map_err(|_| "Could not read the backup.".to_string())
                    .and_then(|raw| Backup::parse(target, &raw));
                handle.update(move |s, _| {
                    if s.id == id
                        && s.page == Page::Firmware
                        && s.install.target == Some(target)
                        && !s.flash.busy()
                    {
                        s.install.stage = match result {
                            Ok(b) => Stage::Ready(Arc::new(b), None),
                            Err(e) => Stage::Stopped(e),
                        };
                    }
                });
            }),
            Ok(None) => {}
            Err(_) => s.install.stage = Stage::Stopped("Could not open the file chooser.".into()),
        });
    }

    pub fn download_dfu(&mut self, tx: &mut Tx) {
        let (Some(handle), Stage::Download(backup, _)) = (self.handle.clone(), &self.install.stage)
        else {
            return;
        };
        let backup = backup.clone();
        let mut dialog = FileDialogOptions::new().filter("Internal flash", &["bin"]);
        dialog.file_name = Some(format!(
            "{}-before-{}.bin",
            backup.target().firmware.artifact,
            if backup.is_update() {
                "update"
            } else {
                "keyhoarder"
            }
        ));
        tx.pick_save_file(dialog, move |s: &mut State, file, _| match file {
            Ok(Some(file)) if s.install.target == Some(backup.target()) && !s.flash.busy() => {
                s.flash = Flash::Entering;
                spawn_local(async move {
                    let result = file.write(backup.bytes()).await;
                    handle.update(move |s, _| {
                        s.flash = Flash::Idle;
                        if result.is_ok() {
                            s.install.stage = Stage::Confirm(backup);
                        } else {
                            s.install.stage = Stage::Download(
                                backup,
                                Some("Check your download folder and try again.".into()),
                            );
                        }
                    });
                });
            }
            Err(_) => {
                s.install.stage = Stage::Download(
                    backup,
                    Some("Could not open the file chooser. Try again.".into()),
                )
            }
            _ => {}
        });
    }

    fn install_result(&mut self, state: Stage) {
        if matches!(
            state,
            Stage::Stopped(_) | Stage::Ready(_, Some(_)) | Stage::Recovery(_)
        ) {
            clear();
        }
        self.flash = Flash::Idle;
        self.install.stage = state;
    }

    pub fn install_stock(&mut self) {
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
                return self.install_result(Stage::Recovery(STORAGE_ERROR.into()));
            };
            self.flash = Flash::Entering;
            self.install.stage = Stage::Reconnecting;
            crate::device::web::restore_settings(handle, pending, true);
            return;
        }
        let Some(package) = self.install.package.clone() else {
            return;
        };
        self.flash = Flash::Entering;
        match &self.install.stage {
            Stage::Start | Stage::Stopped(_) if target.profile.driver != Driver::FocusN2 => {
                self.install.stage = Stage::Dfu(dfu::Step::Backup, 0, 0);
                spawn_local(async move {
                    let next = match dfu::web::backup(target, dfu_progress(handle.clone())).await {
                        Ok(data) => Stage::Download(Arc::new(data), None),
                        Err(why) => Stage::Stopped(why),
                    };
                    handle.update(move |s, _| s.install_result(next));
                });
            }
            Stage::Confirm(backup) => {
                let backup = backup.clone();
                self.install.stage = Stage::Dfu(dfu::Step::Compare, 0, 0);
                spawn_local(async move {
                    let next =
                        match dfu::web::install(&package, &backup, dfu_progress(handle.clone()))
                            .await
                        {
                            Ok(()) => Stage::Done,
                            Err(why) => Stage::Recovery(why),
                        };
                    handle.update(move |s, _| s.install_result(next));
                });
            }
            Stage::Ready(backup, _) => {
                let backup = backup.clone();
                self.install.stage = Stage::Progress(Step::Checking);
                spawn_local(async move {
                    let show = handle.clone();
                    let result = web::scanners(
                        &package,
                        &backup,
                        move |step| {
                            show.update(move |s, _| s.install.stage = Stage::Progress(step))
                        },
                        checkpoint,
                    )
                    .await;
                    let next = match result {
                        Ok(note) => Stage::Loader(note),
                        Err(Failure::Stopped(why)) => Stage::Ready(backup, Some(why)),
                        Err(why) => why.into(),
                    };
                    handle.update(move |s, _| s.install_result(next));
                });
            }
            Stage::Loader(_) => {
                let Some(mut pending) =
                    read().filter(|p| p.target() == Some(target) && p.phase == Phase::Loader)
                else {
                    return self.install_result(Stage::Recovery(STORAGE_ERROR.into()));
                };
                self.install.stage = Stage::Programming;
                spawn_local(async move {
                    let show = handle.clone();
                    let result = web::controller(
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
                    crate::device::web::restore_settings(handle, pending, false);
                });
            }
            _ => self.flash = Flash::Idle,
        }
    }
}

impl From<Failure> for Stage {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Stopped(e) => Self::Stopped(e),
            Failure::RetryChooser(e) => Self::Loader(Some(e)),
            Failure::Recovery(e) => Self::Recovery(e),
        }
    }
}
