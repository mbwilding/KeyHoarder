//! TOML files for users and firmware records for internal snapshots.

mod file;

use super::{Page, State, Tone, Ui};
use crate::device::factory;
use crate::model::words;
use config_client::model::{WRITE_ORDER as TABLES, table_data};
use config_protocol::{MAX_CHUNK, Request, Response, Table};
use keyboard_settings::{MAX_RECORD, Model};
use rune::{FileDialogOptions, FileHandle, Tx};

fn options(title: &str, extensions: &[&str]) -> FileDialogOptions {
    let mut options = FileDialogOptions::new().filter(tr!("backup.keyboard_backup"), extensions);
    options.title = title.into();
    options
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Restore {
    Backup,
    Discard,
    Defaults,
}

impl State {
    /// The loaded settings as a record.
    pub fn record(&self) -> Result<Vec<u8>, String> {
        let kb = self.ready().ok_or(tr!("backup.no_keyboard_is_connected"))?;
        let mut model = Model::default();
        let reject = |what: &str| tr!("backup.the_keyboard_s_what_do_not_fit", what = what);
        for table in TABLES {
            let data = &kb.tables[table as usize];
            match table {
                Table::MultiActions => model.set_multi_actions(0, &words(data)),
                Table::Keys => model.set_keys(0, &words(data)),
                Table::Chords => model.set_chord_words(0, &words(data)),
                Table::Macros => model.set_macros(0, data),
                Table::Palette => model.set_palette(0, data),
                Table::Colors => model.set_colors(0, data),
            }
            .map_err(|_| reject(tr!("backup.tables")))?;
        }
        for &field in kb.fields.iter().flatten() {
            model
                .set(field, field.get(&kb.settings))
                .map_err(|_| reject(tr!("backup.settings")))?;
        }
        model
            .set_mode(kb.mode)
            .map_err(|_| reject(tr!("backup.lighting")))?;
        for (layer, name) in kb.layer_names.iter().enumerate() {
            model
                .set_layer_name(layer, name)
                .map_err(|_| reject(tr!("backup.layer_names")))?;
        }
        model.screens = kb.screens;
        model.set_default_layer(kb.default_layer.into());
        model.set_keyscan(kb.keyscan);
        while model.remap_step() {}
        let mut out = vec![0; MAX_RECORD];
        let len = model
            .encode_record(&mut out)
            .map_err(|_| reject(tr!("backup.settings")))?;
        out.truncate(len);
        Ok(out)
    }

    /// Writes a record to the keyboard as live edits, then reads everything back. Nothing
    /// reaches flash until it is saved.
    pub fn restore(&mut self, record: &[u8]) {
        let Ok(model) = Model::decode_record(record) else {
            return self.notify(Tone::Bad, tr!("backup.that_file_is_not_a_settings_backup"));
        };
        self.apply_backup(&model, Restore::Backup);
    }

    pub fn factory_board(&self) -> Option<&'static keyboards::Keyboard> {
        let kb = self.ready()?;
        let board = kb.layout?;
        (kb.device.rows == board.rows
            && kb.device.columns == board.columns
            && usize::from(kb.layers()) == keyboard_settings::LAYER_NAMES_COUNT
            && kb.device.tables.map(usize::from) == factory::tables(board)
            && board
                .layers
                .iter()
                .all(|l| l.name.len() <= usize::from(kb.device.layer_name_bytes)))
        .then_some(board)
    }

    pub fn restore_defaults(&mut self) {
        let Some(board) = self.factory_board() else {
            return self.notify(
                Tone::Bad,
                tr!("backup.no_matching_defaults_for_this_keyboard"),
            );
        };
        self.apply_backup(&factory::model(board), Restore::Defaults);
    }

    fn apply_backup(&mut self, model: &Model, source: Restore) {
        let Some(kb) = self.ready() else {
            return self.notify(Tone::Bad, tr!("backup.connect_a_keyboard_first"));
        };
        if self.saving || self.discarding {
            return self.notify(Tone::Bad, tr!("backup.wait_for_the_keyboard_to_finish_the"));
        }
        let screens = kb.screens;
        if screens.is_some_and(|s| s.layouts[0].legacy)
            && model.screens.is_some_and(|s| !s.layouts[0].legacy)
        {
            return self.notify(Tone::Bad, tr!("screens.legacy"));
        }
        let fields = kb.fields.clone();
        let keyscan = kb.keyscan;
        let lighting = kb.layout.is_none_or(|b| b.features.lighting);
        let mode = kb.mode;
        let default_layer = kb.default_layer;
        let names = kb.layer_names.clone();
        let positions = kb.keys.len();
        let sizes = kb.device.tables;
        let active = kb.active_layer;
        self.discarding = source != Restore::Backup;
        for table in TABLES {
            if !lighting && matches!(table, Table::Palette | Table::Colors) {
                continue;
            }
            let mut data = table_data(model, table, positions);
            data.truncate(sizes[table as usize].into());
            if source != Restore::Backup {
                for (index, chunk) in data.chunks(MAX_CHUNK).enumerate() {
                    self.write_bytes(table, index * MAX_CHUNK, chunk);
                }
            } else {
                self.write_table(table, data);
            }
        }
        for field in fields.into_iter().flatten() {
            self.set_setting(field, field.get(model.settings()));
        }
        if lighting && mode != model.mode() {
            self.set_mode(model.mode());
        }
        for (layer, current) in names.iter().enumerate() {
            let name = model.layer_name(layer).unwrap_or("");
            if current != name {
                if let Some(kb) = &mut self.kb {
                    kb.layer_names[layer] = name.into();
                }
                self.write(&Request::WriteLayerName {
                    layer: layer as u8,
                    name,
                });
            }
        }
        if let Some(current) = screens {
            let next = if source == Restore::Defaults {
                Some(nice_view::Screens::factory(current.factory_mode))
            } else {
                model.screens
            };
            if let Some(next) = next {
                for (index, layout) in next.layouts.into_iter().enumerate() {
                    let mut layout = layout;
                    if current.layouts[index].legacy && source == Restore::Defaults {
                        layout =
                            nice_view::Layout::defaults(index == 1, current.factory_mode, true);
                    } else if !current.layouts[index].legacy {
                        layout.upgrade();
                    }
                    self.set_screen(index, layout);
                }
            }
        }
        if u16::from(default_layer) != model.default_layer() {
            self.set_default_layer(model.default_layer().min(u16::from(u8::MAX)) as u8);
        }
        if keyscan != model.keyscan() {
            self.set_keyscan(model.keyscan());
        }
        match source {
            Restore::Backup => {
                self.reload();
                self.notify(
                    Tone::Good,
                    tr!("backup.backup_restored_and_live_save_changes_to"),
                );
            }
            Restore::Defaults => {
                self.go(Page::Layout);
                self.ui = Ui {
                    prefs: self.ui.prefs,
                    ..Ui::default()
                };
                if active != Some(0) {
                    self.select_layer(0);
                }
                self.finish_live_restore(source);
            }
            Restore::Discard => self.finish_live_restore(source),
        }
    }

    pub fn discard(&mut self) {
        let Some(record) = &self.baseline else { return };
        let Ok(model) = Model::decode_record(record) else {
            return self.notify(Tone::Bad, tr!("backup.could_not_read_the_saved_settings"));
        };
        self.apply_backup(&model, Restore::Discard);
    }

    pub(super) fn cancel_discard(&mut self) {
        if std::mem::take(&mut self.discarding) {
            self.reload();
        }
    }

    fn finish_live_restore(&mut self, source: Restore) {
        if !self.discarding {
            return;
        }
        let Some(kb) = &mut self.kb else { return };
        kb.decode();
        self.ui.chord_result = None;
        self.ui.chord = self.ui.chord.min(kb.chords.len().saturating_sub(1));
        self.ui.macro_recording = false;
        self.ui.macro_index = self.ui.macro_index.min(kb.macros.len().saturating_sub(1));
        self.ui.macro_step = None;
        self.choose_color(self.ui.color);

        // Replies arrive in order, so this also waits for every write acknowledgement.
        self.send(&Request::SaveStatus, move |s, response| {
            if !s.discarding {
                return;
            }
            let Response::Save(status) = response else {
                s.cancel_discard();
                return s.notify(
                    Tone::Bad,
                    tr!("backup.could_not_confirm_the_keyboard_changes"),
                );
            };
            s.discarding = false;
            let changed = s.record().ok() != s.baseline;
            if let Some(kb) = &mut s.kb {
                kb.save = Some(status);
                kb.dirty = changed;
            }
            s.notify(
                Tone::Good,
                match (source, changed) {
                    (Restore::Defaults, true) => {
                        tr!("backup.defaults_applied_save_changes_to_keep_them")
                    }
                    (Restore::Defaults, false) => tr!("backup.factory_defaults_are_active"),
                    (_, true) => tr!("backup.changes_discarded_newer_edits_still_need_saving"),
                    (_, false) => tr!("backup.changes_discarded"),
                },
            );
        });
    }

    fn wrote(&mut self, result: std::io::Result<()>) {
        match result {
            Ok(()) => self.notify(Tone::Good, tr!("backup.backup_written")),
            Err(e) => self.notify(Tone::Bad, tr!("backup.the_backup_was_not_written_e", e = e)),
        }
    }

    pub(super) fn read(&mut self, result: std::io::Result<Vec<u8>>) {
        match result {
            Ok(bytes) => {
                let Some(kb) = self.ready() else { return };
                let decoded = if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
                    let Some(target) = self.focus_target() else {
                        return self.notify(
                            Tone::Bad,
                            tr!("backup.this_keyboard_does_not_support_bazecor_imports"),
                        );
                    };
                    firmware_installer::dygma::Backup::parse(target, &bytes).map(|b| b.model)
                } else {
                    file::decode(kb, &bytes)
                };
                match decoded {
                    Ok(model) => self.apply_backup(&model, Restore::Backup),
                    Err(why) => self.notify(Tone::Bad, why),
                }
            }
            Err(e) => self.notify(Tone::Bad, tr!("backup.the_backup_was_not_read_e", e = e)),
        }
    }

    fn write_backup(&mut self, file: FileHandle, record: Vec<u8>) {
        #[cfg(not(target_arch = "wasm32"))]
        self.wrote(file.write_bytes(&record));
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            let id = self.id;
            wasm_bindgen_futures::spawn_local(async move {
                let result = file.write(&record).await;
                handle.update(move |s, _| {
                    if s.id == id {
                        s.wrote(result)
                    }
                });
            });
        }
    }

    fn read_backup(&mut self, file: FileHandle) {
        #[cfg(not(target_arch = "wasm32"))]
        self.read(file.read_bytes());
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            let id = self.id;
            wasm_bindgen_futures::spawn_local(async move {
                let result = file.read().await;
                handle.update(move |s, _| {
                    if s.id == id {
                        s.read(result)
                    }
                });
            });
        }
    }

    /// Asks where to write a backup of the loaded settings.
    pub fn save_backup(&mut self, tx: &mut Tx) {
        let Some(kb) = self.ready() else { return };
        let record = match file::encode(kb) {
            Ok(record) => record,
            Err(why) => return self.notify(Tone::Bad, why),
        };
        let mut dialog = options(tr!("backup.save_a_settings_backup"), &["toml"]);
        dialog.file_name = Some(file::name(kb));
        tx.pick_save_file(dialog, move |s: &mut State, file, _| match file {
            Ok(Some(file)) => s.write_backup(file, record),
            Ok(None) => {}
            Err(e) => s.notify(Tone::Bad, tr!("backup.no_file_dialog_e", e = e)),
        });
    }

    /// Asks for a backup to restore.
    pub fn open_backup(&mut self, tx: &mut Tx) {
        let id = self.id;
        tx.pick_file(
            options(
                tr!("backup.restore_a_settings_backup"),
                if self.supports_flash() {
                    &["toml", "json"]
                } else {
                    &["toml"]
                },
            ),
            move |s: &mut State, file, _| match file {
                _ if s.id != id => (),
                Ok(Some(file)) => s.read_backup(file),
                Ok(None) => {}
                Err(e) => s.notify(Tone::Bad, tr!("backup.no_file_dialog_e", e = e)),
            },
        );
    }
}
