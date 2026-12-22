//! The versioned settings record: tagged sections, each 4 byte aligned, so later firmware can add
//! sections and older firmware skips what it does not know.

use super::{Model, Rejected};
use crate::settings::Settings;

const KEYS: u16 = 1;
const MULTI_ACTIONS: u16 = 2;
const MACROS: u16 = 3;
const PALETTE: u16 = 4;
const COLORS: u16 = 5;
const CHORDS: u16 = 6;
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

/// Lays the record out and keeps the part of it that falls in `out`, which starts `skip`
/// bytes in.
struct Writer<'a> {
    out: &'a mut [u8],
    skip: usize,
    at: usize,
}

impl Writer<'_> {
    fn put(&mut self, at: usize, bytes: &[u8]) {
        let end = self.skip + self.out.len();
        let (from, to) = (at.max(self.skip), (at + bytes.len()).min(end));
        if from < to {
            self.out[from - self.skip..to - self.skip].copy_from_slice(&bytes[from - at..to - at]);
        }
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.put(self.at, bytes);
        self.at += bytes.len();
    }

    fn words(&mut self, words: impl IntoIterator<Item = u16>) {
        for word in words {
            self.bytes(&word.to_le_bytes());
        }
    }

    fn section(&mut self, id: u16, body: impl FnOnce(&mut Self)) {
        let start = self.at;
        self.at += 4;
        body(self);
        let len = self.at - start - 4;
        self.put(start, &id.to_le_bytes());
        self.put(start + 2, &(len as u16).to_le_bytes());
        self.bytes(&[0; 3][..len.next_multiple_of(4) - len]);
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
        let room = out.len();
        let len = self.encode_part(0, out);
        if len > room { Err(Rejected) } else { Ok(len) }
    }

    /// Fills `out` with the record from `skip` bytes in and returns the whole record's length,
    /// for a board that cannot hold a record in memory.
    pub fn encode_part(&self, skip: usize, out: &mut [u8]) -> usize {
        let mut w = Writer { out, skip, at: 0 };
        // Multi-action entries first so keys decode against the aliases they were stored with.
        w.section(MULTI_ACTIONS, |b| {
            b.words(self.settings.multi_actions.iter().copied())
        });
        w.section(KEYS, |b| {
            b.words(self.custom.iter().map(|&code| self.aliases.read(code)))
        });
        w.section(MACROS, |b| b.bytes(&self.settings.macros));
        w.section(PALETTE, |b| b.bytes(&self.settings.palette));
        w.section(COLORS, |b| b.bytes(&self.settings.colors));
        w.section(CHORDS, |b| b.words(self.settings.chords.iter().copied()));
        w.section(MODE, |b| b.bytes(&[self.settings.mode]));
        w.section(SCALARS, |b| {
            const SPEED: usize = Settings::scalar_index("led.speed");
            let count = if self.settings.scalar_at(SPEED) == 100 {
                SPEED
            } else {
                Settings::COUNT
            };
            b.words((0..count).map(|i| self.settings.scalar_at(i)))
        });
        w.section(LAYOUT, |b| {
            // The first byte once hid two fixed layers and is kept so saved records still match.
            b.bytes(&[1, self.keyscan]);
            b.words([self.default_layer]);
        });
        w.section(LAYER_NAMES, |b| {
            for name in &self.layer_names {
                b.bytes(name);
            }
        });
        w.at
    }

    /// Loads a record over the defaults. Unknown sections are skipped, and values that fail
    /// validation keep their defaults. The engine applies everything on the next pass.
    pub fn decode_record(record: &[u8]) -> Result<Self, Rejected> {
        let mut model = Model::default();
        model.load_record(record)?;
        Ok(model)
    }

    /// Loads a record over this model, which is left alone if the record is malformed.
    pub fn load_record(&mut self, record: &[u8]) -> Result<(), Rejected> {
        for load in [false, true] {
            let mut at = 0;
            while at < record.len() {
                let header = record.get(at..at + 4).ok_or(Rejected)?;
                let id = u16::from_le_bytes([header[0], header[1]]);
                let len = usize::from(u16::from_le_bytes([header[2], header[3]]));
                let data = record.get(at + 4..at + 4 + len).ok_or(Rejected)?;
                at += 4 + ((len + 3) & !3);
                if load {
                    self.load_section(id, data);
                }
            }
        }
        self.mark_all();
        Ok(())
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
            CHORDS => {
                for (dst, word) in self.settings.chords.iter_mut().zip(words(data)) {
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
                if let [_, keyscan, lo, hi, ..] = *data {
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
        self.chord_dirty = true;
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
