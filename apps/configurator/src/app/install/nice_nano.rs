use super::{Flash, Install, State, run};
use firmware_installer::uf2::{self, Image, InstallError};
use rune::{FileDialogOptions, Tx};
use std::sync::Arc;

pub(crate) struct Update {
    pub board: &'static keyboards::Keyboard,
    pub files: [&'static keyboards::Firmware; 2],
    pub images: [Option<Arc<Image>>; 2],
    pub pairing: Option<uf2::Pairing>,
    pub keep: bool,
    pub fetching: bool,
    pub saved: [bool; 2],
    pub copied: [bool; 2],
    pub error: Option<String>,
}

impl Update {
    fn image(&self, index: usize) -> Option<Arc<Image>> {
        let image = self.images.get(index)?.as_ref()?;
        if self.keep {
            Some(image.clone())
        } else {
            Some(Arc::new(image.paired(self.pairing.as_ref()?)))
        }
    }

    pub fn started(&self) -> bool {
        self.copied.contains(&true) || self.saved.contains(&true)
    }
}

impl Install {
    pub fn selected(&self) -> bool {
        self.target.is_some() || self.nano.is_some()
    }
}

impl State {
    pub fn open_nano(&mut self, board: &'static keyboards::Keyboard) {
        let Some(files) = uf2::halves(board) else {
            return;
        };
        if self.flash.busy()
            || self.saving
            || self.discarding
            || self.ready().is_some_and(|kb| kb.dirty)
        {
            return;
        }
        if self.ready().is_some() {
            self.show_installer();
        }
        self.install = Install {
            request: super::super::manager::next_id(),
            nano: Some(Update {
                board,
                files,
                images: [None, None],
                pairing: None,
                keep: false,
                fetching: false,
                saved: [false; 2],
                copied: [false; 2],
                error: None,
            }),
            ..Default::default()
        };
    }

    pub fn nano_mode(&mut self, keep: bool) {
        let Some(nano) = self.install.nano.as_mut() else {
            return;
        };
        if self.flash.busy() || nano.started() {
            return;
        }
        nano.error = None;
        nano.keep = keep;
        if keep {
            nano.pairing = None;
        } else if nano.pairing.is_none() {
            match uf2::Pairing::generate() {
                Ok(pairing) => nano.pairing = Some(pairing),
                Err(error) => nano.error = Some(error.to_string()),
            }
        }
    }

    pub fn download_nano(&mut self) {
        let (Some(handle), Some(nano)) = (self.handle.clone(), self.install.nano.as_mut()) else {
            return;
        };
        if self.flash.busy() || nano.started() {
            return;
        }
        let id = self.install.request;
        let artifacts = nano.files.map(|f| f.artifact);
        self.flash = Flash::Downloading;
        nano.fetching = true;
        nano.images = [None, None];
        nano.error = None;
        run(move || async move {
            let result = firmware_installer::Hosted::halves(artifacts)
                .await
                .and_then(|[left, right]| {
                    let validate = |bytes, artifact| {
                        Image::check(bytes, artifact)
                            .map(Arc::new)
                            .ok_or_else(|| format!("{artifact}.uf2 failed verification."))
                    };
                    Ok([
                        validate(left, artifacts[0])?,
                        validate(right, artifacts[1])?,
                    ])
                });
            handle.update(move |s, _| {
                if s.install.request != id {
                    return;
                }
                s.flash = Flash::Idle;
                if let Some(nano) = s.install.nano.as_mut() {
                    nano.fetching = false;
                    match result {
                        Ok(images) => nano.images = images.map(Some),
                        Err(error) => nano.error = Some(error),
                    }
                }
            });
        });
    }

    pub fn choose_nano(&mut self, index: usize, tx: &mut Tx) {
        #[cfg(target_arch = "wasm32")]
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(firmware) = self
            .install
            .nano
            .as_ref()
            .and_then(|n| n.files.get(index).copied())
        else {
            return;
        };
        if self.flash.busy() {
            return;
        }
        let id = self.install.request;
        let options = FileDialogOptions::new().filter(tr!("install.firmware_file"), &["uf2"]);
        tx.pick_file(options, move |s: &mut State, file, _| {
            if s.install.request != id || s.flash.busy() {
                return;
            }
            let Some(nano) = s.install.nano.as_mut() else {
                return;
            };
            let file = match file {
                Ok(Some(f)) => f,
                Ok(None) => return,
                Err(_) => {
                    nano.error = Some(tr!("install.could_not_read_this_firmware_file").into());
                    return;
                }
            };
            let loaded = move |state: &mut State, bytes: std::io::Result<Vec<u8>>| {
                if state.install.request != id {
                    return;
                }
                state.flash = Flash::Idle;
                let Some(nano) = state.install.nano.as_mut() else {
                    return;
                };
                nano.images[index] = bytes
                    .ok()
                    .and_then(|bytes| Image::check(bytes, firmware.artifact))
                    .map(Arc::new);
                nano.error = nano.images[index].is_none().then(|| {
                    format!(
                        "{} {}.uf2",
                        tr!("install.could_not_read_this_firmware_file"),
                        firmware.artifact
                    )
                });
            };
            #[cfg(not(target_arch = "wasm32"))]
            loaded(s, file.read_range_bytes(0, uf2::MAX_BYTES + 1));
            #[cfg(target_arch = "wasm32")]
            {
                s.flash = Flash::Downloading;
                run(move || async move {
                    let bytes = file.read_range(0, uf2::MAX_BYTES + 1).await;
                    handle.update(move |s, _| loaded(s, bytes));
                });
            }
        });
    }

    pub fn install_nano(&mut self, index: usize, save: bool, tx: &mut Tx) {
        if self.flash.busy() || !self.risk_cleared() {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(nano) = self.install.nano.as_ref() else {
            return;
        };
        let Some(image) = nano.image(index) else {
            return;
        };
        let id = self.install.request;
        let name = format!("{}.uf2", nano.files[index].artifact);
        let completed = move |result: Result<(), InstallError>| {
            handle.update(move |s, _| {
                if s.install.request != id {
                    return;
                }
                s.flash = Flash::Idle;
                let Some(nano) = s.install.nano.as_mut() else {
                    return;
                };
                nano.error = match result {
                    Ok(()) => {
                        if save {
                            nano.saved[index] = true;
                        } else {
                            nano.copied[index] = true;
                        }
                        None
                    }
                    Err(InstallError::Cancelled) => None,
                    Err(InstallError::Drive) => Some(tr!("nano.drive").into()),
                    Err(InstallError::Write) => Some(tr!("nano.write").into()),
                    Err(InstallError::Picker) => Some(tr!("nano.manual").into()),
                };
            })
        };
        self.flash = Flash::Downloading;
        if save {
            let mut options =
                FileDialogOptions::new().filter(tr!("install.firmware_file"), &["uf2"]);
            options.file_name = Some(name);
            tx.pick_save_file(options, move |s: &mut State, choice, _| {
                if s.install.request != id {
                    return;
                }
                match choice {
                    Ok(Some(file)) if file.name().to_ascii_lowercase().ends_with(".uf2") => {
                        run(move || async move {
                            completed(
                                file.write(image.bytes())
                                    .await
                                    .map_err(|_| InstallError::Write),
                            );
                        })
                    }
                    Ok(None) => s.flash = Flash::Idle,
                    _ => completed(Err(InstallError::Write)),
                }
            });
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        tx.open_folder(FileDialogOptions::new(), move |s: &mut State, choice, _| {
            if s.install.request != id {
                return;
            }
            match choice {
                Ok(Some(path)) => run(move || async move {
                    completed(image.install(&path));
                }),
                Ok(None) => s.flash = Flash::Idle,
                Err(_) => {
                    s.flash = Flash::Idle;
                    completed(Err(InstallError::Picker));
                }
            }
        });
        #[cfg(target_arch = "wasm32")]
        run(move || async move {
            completed(image.install().await);
        });
    }
}
