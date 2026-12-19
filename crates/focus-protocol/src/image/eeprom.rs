//! Host replay of WirelessLibs 10edd2a EEPROM.cpp using disposable pages.
use super::{Error, FIELDS, Focus, SIZE, State, encode};

mod model;
#[cfg(feature = "host-model")]
pub(super) use model::MetadataTimers;
pub(super) use model::SAVE_DELAY_MS;
pub use model::{Eeprom, Metadata, Operation, Outcome};

impl Focus {
    pub(crate) fn record_image_edit(&mut self) {
        if self.image_state == State::Volatile {
            return;
        }
        let name = core::str::from_utf8(&self.line.head[..self.line.len]).unwrap();
        self.model.settings.repairs.edited(name);
        if !self.image_commit {
            self.model.alias_rewrites = false;
        }
        self.image_commit |= match name {
            "keymap.onlyCustom" | "settings.defaultLayer" => {
                self.image_state = State::Saved;
                true
            }
            "hardware.keyscanInterval"
            | "keymap.custom"
            | "superkeys.map"
            | "combos.map"
            | "macros.map"
            | "palette"
            | "colormap.map" => true,
            _ => FIELDS.iter().any(|&(field, _, _)| field == name),
        };
    }
}

impl Eeprom {
    /// Call after each completed Focus frame in a restored session.
    pub fn capture(&mut self, focus: &mut Focus, now_ms: u32) -> Result<bool, Error> {
        if !focus.image_commit {
            return Ok(false);
        }
        let mut next = *self.buffer();
        encode(focus, &mut next)?;
        self.put(&next);
        if core::mem::take(&mut focus.model.alias_rewrites) {
            self.mark_dirty();
        }
        self.commit(now_ms);
        focus.image_commit = false;
        Ok(true)
    }
}
