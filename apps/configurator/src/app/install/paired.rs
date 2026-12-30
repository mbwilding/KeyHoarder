use super::{Flash, Install, State, run};
use firmware_installer::paired::{InstallError, MAX_BYTES, Update};
use rune::{FileDialogOptions, Tx};

impl Install {
    pub fn selected(&self) -> bool {
        self.target.is_some() || self.paired.is_some()
    }
}

impl State {
    pub fn open_pair(&mut self, board: &'static keyboards::Keyboard) {
        let Some(update) = Update::new(board) else {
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
            paired: Some(update),
            ..Default::default()
        };
    }

    pub fn pair_mode(&mut self, keep: bool) {
        let Some(pairing) = self.install.paired.as_mut() else {
            return;
        };
        if self.flash.busy() || pairing.started() {
            return;
        }
        pairing.set_mode(keep);
    }

    pub fn download_pair(&mut self) {
        let (Some(handle), Some(pairing)) = (self.handle.clone(), self.install.paired.as_mut())
        else {
            return;
        };
        if self.flash.busy() || pairing.started() {
            return;
        }
        let id = self.install.request;
        let Some(artifacts) = pairing.begin_download() else {
            return;
        };
        self.flash = Flash::Downloading;
        run(move || async move {
            let result = Update::download(artifacts).await;
            handle.update(move |s, _| {
                if s.install.request != id {
                    return;
                }
                s.flash = Flash::Idle;
                if let Some(pairing) = s.install.paired.as_mut() {
                    pairing.downloaded(result);
                }
            });
        });
    }

    pub fn choose_component(&mut self, index: usize, tx: &mut Tx) {
        #[cfg(target_arch = "wasm32")]
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(firmware) = self.install.paired.as_ref().and_then(|n| n.filename(index)) else {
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
            let Some(pairing) = s.install.paired.as_mut() else {
                return;
            };
            let file = match file {
                Ok(Some(f)) => f,
                Ok(None) => return,
                Err(_) => {
                    pairing.error = Some(tr!("install.could_not_read_this_firmware_file").into());
                    return;
                }
            };
            let loaded = move |state: &mut State, bytes: std::io::Result<Vec<u8>>| {
                if state.install.request != id {
                    return;
                }
                state.flash = Flash::Idle;
                let Some(pairing) = state.install.paired.as_mut() else {
                    return;
                };
                pairing.error = (!pairing.accept(index, bytes.ok())).then(|| {
                    format!(
                        "{} {firmware}",
                        tr!("install.could_not_read_this_firmware_file")
                    )
                });
            };
            #[cfg(not(target_arch = "wasm32"))]
            loaded(s, file.read_range_bytes(0, MAX_BYTES + 1));
            #[cfg(target_arch = "wasm32")]
            {
                s.flash = Flash::Downloading;
                run(move || async move {
                    let bytes = file.read_range(0, MAX_BYTES + 1).await;
                    handle.update(move |s, _| loaded(s, bytes));
                });
            }
        });
    }

    pub fn install_pair(&mut self, index: usize, save: bool, tx: &mut Tx) {
        if self.flash.busy() || !self.risk_cleared() {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(pairing) = self.install.paired.as_ref() else {
            return;
        };
        let Some(image) = pairing.image(index) else {
            return;
        };
        let id = self.install.request;
        let name = pairing.filename(index);
        let completed = move |result: Result<(), InstallError>| {
            handle.update(move |s, _| {
                if s.install.request != id {
                    return;
                }
                s.flash = Flash::Idle;
                let Some(pairing) = s.install.paired.as_mut() else {
                    return;
                };
                pairing.error = match result {
                    Ok(()) => {
                        pairing.completed(index, save);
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
            options.file_name = name;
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
