//! TOML files for users and firmware records for internal snapshots.

mod file;

use super::{State, Tone};
use crate::model::words;
use config_protocol::{MAX_CHUNK, Request, Response, Table};
use keyboard_settings::{MAX_RECORD, Model};
use rune::{FileDialogOptions, FileHandle, Tx};

const TABLES: [Table; 6] = [
    Table::MultiActions,
    Table::Keys,
    Table::Chords,
    Table::Macros,
    Table::Palette,
    Table::Colors,
];

fn options(title: &str) -> FileDialogOptions {
    let mut options = FileDialogOptions::new().filter("Keyboard backup", &["toml"]);
    options.title = title.into();
    options
}

impl State {
    /// The loaded settings as a record.
    pub fn record(&self) -> Result<Vec<u8>, String> {
        let kb = self.ready().ok_or("No keyboard is connected.")?;
        let mut model = Model::default();
        let reject = |what: &str| format!("The keyboard's {what} do not fit this backup format.");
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
            .map_err(|_| reject("tables"))?;
        }
        if !Model::supports_scalar_count(kb.scalars.len()) {
            return Err(reject("settings"));
        }
        for (index, scalar) in kb.scalars.iter().enumerate() {
            model
                .set_scalar(index, scalar.value)
                .map_err(|_| reject("settings"))?;
        }
        model.set_mode(kb.mode).map_err(|_| reject("lighting"))?;
        for (layer, name) in kb.layer_names.iter().enumerate() {
            model
                .set_layer_name(layer, name)
                .map_err(|_| reject("layer names"))?;
        }
        model.set_default_layer(kb.default_layer.into());
        model.set_keyscan(kb.keyscan);
        while model.remap_step() {}
        let mut out = vec![0; MAX_RECORD];
        let len = model
            .encode_record(&mut out)
            .map_err(|_| reject("settings"))?;
        out.truncate(len);
        Ok(out)
    }

    /// Writes a record to the keyboard as live edits, then reads everything back. Nothing
    /// reaches flash until it is saved.
    pub fn restore(&mut self, record: &[u8]) {
        let Ok(model) = Model::decode_record(record) else {
            return self.notify(
                Tone::Bad,
                "That file is not a settings backup for this firmware.",
            );
        };
        self.apply_backup(&model, false);
    }

    fn apply_backup(&mut self, model: &Model, discard: bool) {
        let Some(kb) = self.ready() else {
            return self.notify(Tone::Bad, "Connect a keyboard first.");
        };
        if self.saving || self.discarding || !model.fits_scalar_count(kb.scalars.len()) {
            return self.notify(Tone::Bad, "This keyboard cannot take that backup.");
        }
        let changes: Vec<_> = kb
            .scalars
            .iter()
            .enumerate()
            .filter_map(|(index, scalar)| {
                let value = model.scalar(index)?;
                (value != scalar.value).then_some((index, value))
            })
            .collect();
        let keyscan = kb.keyscan;
        let lighting = kb.layout.is_none_or(|b| b.features.lighting);
        let mode = kb.mode;
        let default_layer = kb.default_layer;
        let names = kb.layer_names.clone();
        let positions = kb.keys.len();
        let sizes = kb.device.tables;
        let bytes = |w: &[u16]| -> Vec<u8> { w.iter().flat_map(|v| v.to_le_bytes()).collect() };
        let keys: Vec<u16> = (0..positions).map(|i| model.key(i).unwrap_or(0)).collect();
        self.discarding = discard;
        for table in TABLES {
            if !lighting && matches!(table, Table::Palette | Table::Colors) {
                continue;
            }
            let mut data = match table {
                Table::MultiActions => bytes(model.multi_actions()),
                Table::Keys => bytes(&keys),
                Table::Chords => bytes(model.chords()),
                Table::Macros => model.macros().to_vec(),
                Table::Palette => model.palette().to_vec(),
                Table::Colors => model.colors().to_vec(),
            };
            data.truncate(sizes[table as usize].into());
            if discard {
                for (index, chunk) in data.chunks(MAX_CHUNK).enumerate() {
                    self.write_bytes(table, index * MAX_CHUNK, chunk);
                }
            } else {
                self.write_table(table, data);
            }
        }
        for (index, value) in changes {
            self.set_scalar(index, value);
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
        if u16::from(default_layer) != model.default_layer() {
            self.set_default_layer(model.default_layer().min(u16::from(u8::MAX)) as u8);
        }
        if keyscan != model.keyscan() {
            self.set_keyscan(model.keyscan());
        }
        if discard {
            self.finish_discard();
        } else {
            self.reload();
            self.notify(
                Tone::Good,
                "Backup restored and live. Save changes to keep it.",
            );
        }
    }

    pub fn discard(&mut self) {
        let Some(record) = &self.baseline else { return };
        let Ok(model) = Model::decode_record(record) else {
            return self.notify(Tone::Bad, "Could not read the saved settings.");
        };
        self.apply_backup(&model, true);
    }

    pub(super) fn cancel_discard(&mut self) {
        if std::mem::take(&mut self.discarding) {
            self.reload();
        }
    }

    fn finish_discard(&mut self) {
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
        self.send(&Request::SaveStatus, |s, response| {
            if !s.discarding {
                return;
            }
            let Response::Save(status) = response else {
                s.cancel_discard();
                return s.notify(Tone::Bad, "Could not confirm the discarded changes.");
            };
            s.discarding = false;
            let changed = s.record().ok() != s.baseline;
            if let Some(kb) = &mut s.kb {
                kb.save = Some(status);
                kb.dirty = changed;
            }
            s.notify(
                Tone::Good,
                if changed {
                    "Changes discarded. Newer edits still need saving."
                } else {
                    "Changes discarded."
                },
            );
        });
    }

    fn wrote(&mut self, result: std::io::Result<()>) {
        match result {
            Ok(()) => self.notify(Tone::Good, "Backup written."),
            Err(e) => self.notify(Tone::Bad, format!("The backup was not written: {e}")),
        }
    }

    fn read(&mut self, result: std::io::Result<Vec<u8>>) {
        match result {
            Ok(bytes) => {
                let Some(kb) = self.ready() else { return };
                match file::decode(kb, &bytes) {
                    Ok(model) => self.apply_backup(&model, false),
                    Err(why) => self.notify(Tone::Bad, why),
                }
            }
            Err(e) => self.notify(Tone::Bad, format!("The backup was not read: {e}")),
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
        let mut dialog = options("Save a settings backup");
        dialog.file_name = Some(file::name(kb));
        tx.pick_save_file(dialog, move |s: &mut State, file, _| match file {
            Ok(Some(file)) => s.write_backup(file, record),
            Ok(None) => {}
            Err(e) => s.notify(Tone::Bad, format!("No file dialog: {e}")),
        });
    }

    /// Asks for a backup to restore.
    pub fn open_backup(&mut self, tx: &mut Tx) {
        let id = self.id;
        tx.pick_file(
            options("Restore a settings backup"),
            move |s: &mut State, file, _| match file {
                _ if s.id != id => (),
                Ok(Some(file)) => s.read_backup(file),
                Ok(None) => {}
                Err(e) => s.notify(Tone::Bad, format!("No file dialog: {e}")),
            },
        );
    }
}
