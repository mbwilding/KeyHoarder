//! The versioned settings record: tagged sections, each 4 byte aligned, so later firmware can add
//! sections and older firmware skips what it does not know.

use super::{Model, Rejected};
use crate::settings::Settings;

const KEYS: u16 = 1;
const MULTI_ACTIONS: u16 = 2;
const MACROS: u16 = 3;
const PALETTE: u16 = 4;
const COLORS: u16 = 5;
const COMBOS: u16 = 6;
// 7 held the scalars while tap-hold and multi-action keys had separate timing.
const SCALARS: u16 = 11;
const LAYOUT: u16 = 8;
const LAYER_NAMES: u16 = 9;
const MODE: u16 = 10;

pub const LAYER_NAME_BYTES: usize = 12;
pub const LAYER_NAMES_COUNT: usize = 10;

/// The largest record the current model can produce.
pub const MAX_RECORD: usize = 10 * 4
    + keyboard_engine::geometry::KEYS * 2
    + 774 * 2
    + 2048
    + 64
    + keyboard_engine::geometry::COLORS
    + 289 * 2
    + 2
    + Settings::COUNT * 2
    + 4
    + LAYER_NAMES_COUNT * LAYER_NAME_BYTES
    + 4
    + 3 * 4;

struct Writer<'a> {
    out: &'a mut [u8],
    at: usize,
}

impl Writer<'_> {
    fn section(&mut self, id: u16, body: impl FnOnce(&mut Body<'_>)) -> Result<(), Rejected> {
        let start = self.at;
        let data = start + 4;
        let mut body_writer = Body {
            out: self.out.get_mut(data..).ok_or(Rejected)?,
            len: 0,
            overflow: false,
        };
        body(&mut body_writer);
        if body_writer.overflow {
            return Err(Rejected);
        }
        let len = body_writer.len;
        let header = self.out.get_mut(start..data).ok_or(Rejected)?;
        header[..2].copy_from_slice(&id.to_le_bytes());
        header[2..].copy_from_slice(&(len as u16).to_le_bytes());
        let padded = (len + 3) & !3;
        let pad = self
            .out
            .get_mut(data + len..data + padded)
            .ok_or(Rejected)?;
        pad.fill(0);
        self.at = data + padded;
        Ok(())
    }
}

struct Body<'a> {
    out: &'a mut [u8],
    len: usize,
    overflow: bool,
}

impl Body<'_> {
    fn bytes(&mut self, bytes: &[u8]) {
        match self.out.get_mut(self.len..self.len + bytes.len()) {
            Some(slot) => {
                slot.copy_from_slice(bytes);
                self.len += bytes.len();
            }
            None => self.overflow = true,
        }
    }

    fn words(&mut self, words: impl IntoIterator<Item = u16>) {
        for word in words {
            self.bytes(&word.to_le_bytes());
        }
    }
}

fn words(data: &[u8]) -> impl Iterator<Item = u16> + '_ {
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|w| u16::from_le_bytes(*w))
}

impl Model {
    /// Encodes the persistent settings into `out` and returns the record length.
    pub fn encode_record(&self, out: &mut [u8]) -> Result<usize, Rejected> {
        let mut w = Writer { out, at: 0 };
        // Multi-action entries first so keys decode against the aliases they were stored with.
        w.section(MULTI_ACTIONS, |b| b.words(self.settings.multi_actions))?;
        w.section(KEYS, |b| {
            b.words(self.custom.iter().map(|&code| self.aliases.read(code)))
        })?;
        w.section(MACROS, |b| b.bytes(&self.settings.macros))?;
        w.section(PALETTE, |b| b.bytes(&self.settings.palette))?;
        w.section(COLORS, |b| b.bytes(&self.settings.colors))?;
        w.section(COMBOS, |b| b.words(self.settings.combos))?;
        w.section(MODE, |b| b.bytes(&[self.settings.mode]))?;
        w.section(SCALARS, |b| {
            b.words((0..Settings::COUNT).map(|i| self.settings.scalar_at(i)))
        })?;
        w.section(LAYOUT, |b| {
            b.bytes(&[u8::from(self.only_custom), self.keyscan]);
            b.words([self.default_layer]);
        })?;
        w.section(LAYER_NAMES, |b| {
            for name in &self.layer_names {
                b.bytes(name);
            }
        })?;
        Ok(w.at)
    }

    /// Loads a record over the defaults. Unknown sections are skipped, and values that fail
    /// validation keep their defaults. The engine applies everything on the next pass.
    pub fn decode_record(record: &[u8]) -> Result<Self, Rejected> {
        let mut model = Model::default();
        let mut at = 0;
        while at < record.len() {
            let header = record.get(at..at + 4).ok_or(Rejected)?;
            let id = u16::from_le_bytes([header[0], header[1]]);
            let len = usize::from(u16::from_le_bytes([header[2], header[3]]));
            let data = record.get(at + 4..at + 4 + len).ok_or(Rejected)?;
            at += 4 + ((len + 3) & !3);
            model.load_section(id, data);
        }
        model.mark_all();
        Ok(model)
    }

    fn load_section(&mut self, id: u16, data: &[u8]) {
        let fill = |dst: &mut [u8]| {
            let n = dst.len().min(data.len());
            dst[..n].copy_from_slice(&data[..n]);
        };
        match id {
            MULTI_ACTIONS => {
                for (dst, word) in self.settings.multi_actions.iter_mut().zip(words(data)) {
                    *dst = word;
                }
            }
            KEYS => {
                let mut keys = [0u16; keyboard_engine::geometry::KEYS];
                let count = words(data)
                    .zip(keys.iter_mut())
                    .map(|(w, k)| *k = w)
                    .count();
                let _ = self.set_keys(0, &keys[..count]);
            }
            MACROS => fill(&mut self.settings.macros),
            PALETTE => fill(&mut self.settings.palette),
            COLORS => fill(&mut self.settings.colors),
            COMBOS => {
                for (dst, word) in self.settings.combos.iter_mut().zip(words(data)) {
                    *dst = word;
                }
            }
            MODE => {
                if let Some(&mode) = data.first().filter(|&&m| m <= 10) {
                    self.settings.mode = mode;
                }
            }
            SCALARS => {
                for (i, value) in words(data).enumerate().take(Settings::COUNT) {
                    if let Some((_, min, max)) = Settings::field(i)
                        && (min..=max).contains(&value)
                    {
                        self.settings.set_scalar_at(i, value);
                    }
                }
            }
            LAYOUT => {
                if let [only, keyscan, lo, hi, ..] = *data {
                    self.only_custom = only == 1;
                    self.keyscan = keyscan;
                    self.default_layer = u16::from_le_bytes([lo, hi]);
                }
            }
            LAYER_NAMES => {
                for (name, chunk) in self
                    .layer_names
                    .iter_mut()
                    .zip(data.as_chunks::<LAYER_NAME_BYTES>().0)
                {
                    if valid_name(chunk) {
                        *name = *chunk;
                    }
                }
            }
            _ => {}
        }
    }

    /// Ask the engine to apply every setting, as after a cold restore.
    pub(crate) fn mark_all(&mut self) {
        self.keymap_dirty = true;
        self.combo_dirty = true;
        self.entry_map_dirty = true;
        self.tap_hold_dirty = true;
        self.pointer_dirty = true;
        self.idle_dirty = true;
        self.shift_dirty = true;
        self.macro_dirty = true;
        self.lighting.palette = true;
        self.lighting.colors = true;
        self.lighting.brightness = true;
        self.lighting.mode = true;
        self.keyscan_pending = true;
        self.remap_remaining = Some(super::Remap::Keys(self.entry_end));
    }

    pub fn layer_name(&self, layer: usize) -> Option<&str> {
        let name = self.layer_names.get(layer)?;
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        core::str::from_utf8(&name[..end]).ok()
    }

    pub fn set_layer_name(&mut self, layer: usize, name: &str) -> Result<(), Rejected> {
        let slot = self.layer_names.get_mut(layer).ok_or(Rejected)?;
        let bytes = name.as_bytes();
        if bytes.len() > LAYER_NAME_BYTES || bytes.contains(&0) {
            return Err(Rejected);
        }
        *slot = [0; LAYER_NAME_BYTES];
        slot[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}

fn valid_name(name: &[u8; LAYER_NAME_BYTES]) -> bool {
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    name[end..].iter().all(|&b| b == 0) && core::str::from_utf8(&name[..end]).is_ok()
}
