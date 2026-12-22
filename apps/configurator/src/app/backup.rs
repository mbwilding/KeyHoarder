//! Settings backups in the firmware's record format, the same file `neuron-flash --backup`
//! writes.

use super::{State, Tone};
use crate::model::words;
use config_protocol::{Request, Table};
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
    let mut options = FileDialogOptions::new().filter("Settings backup", &["record"]);
    options.title = title.into();
    options.file_name = Some("keyboard.record".into());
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
        if kb.scalars.len() != Model::scalar_count() {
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
        let Some(kb) = self.ready() else {
            return self.notify(Tone::Bad, "Connect a keyboard first.");
        };
        if self.loading || kb.scalars.len() != Model::scalar_count() {
            return self.notify(Tone::Bad, "This keyboard cannot take that backup.");
        }
        let layers = kb.layer_names.len();
        let positions = kb.keys.len();
        let sizes = kb.device.tables;
        let bytes = |w: &[u16]| -> Vec<u8> { w.iter().flat_map(|v| v.to_le_bytes()).collect() };
        let keys: Vec<u16> = (0..positions).map(|i| model.key(i).unwrap_or(0)).collect();
        for table in TABLES {
            let mut data = match table {
                Table::MultiActions => bytes(model.multi_actions()),
                Table::Keys => bytes(&keys),
                Table::Chords => bytes(model.chords()),
                Table::Macros => model.macros().to_vec(),
                Table::Palette => model.palette().to_vec(),
                Table::Colors => model.colors().to_vec(),
            };
            data.truncate(sizes[table as usize].into());
            self.write_table(table, data);
        }
        for index in 0..Model::scalar_count() {
            self.write(&Request::WriteScalar {
                index: index as u16,
                value: model.scalar(index).unwrap_or(0),
            });
        }
        self.write(&Request::WriteMode { mode: model.mode() });
        for layer in 0..layers {
            self.write(&Request::WriteLayerName {
                layer: layer as u8,
                name: model.layer_name(layer).unwrap_or(""),
            });
        }
        self.write(&Request::WriteDefaultLayer {
            layer: model.default_layer().min(u16::from(u8::MAX)) as u8,
        });
        self.write(&Request::WriteKeyscan {
            interval: model.keyscan(),
        });
        self.reload();
        self.notify(
            Tone::Good,
            "Backup restored and live. Save changes to keep it.",
        );
    }

    /// Writes back the settings as they were last read clean or saved, as live edits.
    pub fn discard(&mut self) {
        let Some(record) = self.baseline.clone() else {
            return;
        };
        self.discarding = true;
        self.restore(&record);
        if !self.loading && self.ready().is_none_or(|kb| kb.dirty) {
            self.discarding = false;
        } else {
            self.notify(Tone::Good, "Changes discarded.");
        }
    }

    fn wrote(&mut self, result: std::io::Result<()>) {
        match result {
            Ok(()) => self.notify(Tone::Good, "Backup written."),
            Err(e) => self.notify(Tone::Bad, format!("The backup was not written: {e}")),
        }
    }

    fn read(&mut self, result: std::io::Result<Vec<u8>>) {
        match result {
            Ok(bytes) => self.restore(&bytes),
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
        let record = match self.record() {
            Ok(record) => record,
            Err(why) => return self.notify(Tone::Bad, why),
        };
        tx.pick_save_file(
            options("Save a settings backup"),
            move |s: &mut State, file, _| match file {
                Ok(Some(file)) => s.write_backup(file, record),
                Ok(None) => {}
                Err(e) => s.notify(Tone::Bad, format!("No file dialog: {e}")),
            },
        );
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
