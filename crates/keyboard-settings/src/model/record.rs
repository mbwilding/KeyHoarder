//! The versioned settings record: tagged sections, each 4 byte aligned, so later firmware can add
//! sections and older firmware skips what it does not know.

use super::{Model, Rejected};
use crate::{Field, Schema, table_sizes};
use keyboard_engine::chords::EMPTY_ROW;

const KEYS: u16 = 1;
const MULTI_ACTIONS: u16 = 2;
const MACROS: u16 = 3;
const PALETTE: u16 = 4;
const CHORDS: u16 = 6;
const LAYOUT: u16 = 8;
const LAYER_NAMES: u16 = 9;
const MODE: u16 = 10;
const SETTINGS: u16 = 12;
const PACKED_COLORS: u16 = 13;

#[cfg(feature = "screens")]
const SCREENS: u16 = 14;
#[cfg(feature = "screens")]
const SCREEN_SIZE: usize = section(true, keyboard_screens::SCREENS_BYTES);
#[cfg(not(feature = "screens"))]
const SCREEN_SIZE: usize = 0;

// Six ID bits and two encoding bits for false, true, byte or little endian word.
const ID: u8 = 0x3f;
const TRUE: u8 = 0x40;
const BYTE: u8 = 0x80;
const WORD: u8 = 0xc0;

const fn setting_bytes(schema: &Schema) -> usize {
    let mut i = 0;
    let mut size = 0;
    while i < schema.fields().len() {
        let field = schema.fields()[i];
        assert!(field as u8 <= ID);
        size += match field.range().1 {
            0..=1 => 1,
            2..=255 => 2,
            _ => 3,
        };
        i += 1;
    }
    size
}

fn read_setting(data: &mut &[u8]) -> Result<(u8, u16), Rejected> {
    let (&tag, rest) = data.split_first().ok_or(Rejected)?;
    let (value, rest) = match tag & !ID {
        0 => (0, rest),
        TRUE => (1, rest),
        BYTE => {
            let (&byte, rest) = rest.split_first().ok_or(Rejected)?;
            (u16::from(byte), rest)
        }
        _ => {
            let (&word, rest) = rest.split_first_chunk().ok_or(Rejected)?;
            (u16::from_le_bytes(word), rest)
        }
    };
    *data = rest;
    Ok((tag & ID, value))
}

pub use keyboard_links::LAYER_NAME_BYTES;
pub const LAYER_NAMES_COUNT: usize = keyboard_engine::geometry::LAYERS;

const fn section(enabled: bool, size: usize) -> usize {
    if enabled {
        4 + size.next_multiple_of(4)
    } else {
        0
    }
}

pub const fn record_capacity(board: &keyboards::Keyboard) -> usize {
    let features = board.features;
    let [keys, multi, chords, macros, palette, colors] = table_sizes(board);
    section(true, keys)
        + section(features.multi, multi)
        + section(features.macros, macros)
        + section(features.lighting, palette)
        + section(features.lighting, colors / 2)
        + section(features.chords, chords)
        + section(features.lighting, 1)
        + section(true, setting_bytes(&Schema::for_board(board)))
        + section(true, 4)
        + section(true, LAYER_NAMES_COUNT * LAYER_NAME_BYTES)
        + SCREEN_SIZE
}

pub const MAX_RECORD: usize = {
    let mut largest = 0;
    let mut i = 0;
    while i < keyboards::ALL.len() {
        let n = record_capacity(&keyboards::ALL[i]);
        if n > largest {
            largest = n;
        }
        i += 1;
    }
    largest
};

/// Lays the record out and keeps the part of it that falls in `out`, which starts `skip`
/// bytes in. Everything outside that part is skipped without reading it.
struct Writer<'a> {
    out: &'a mut [u8],
    skip: usize,
    at: usize,
}

impl Writer<'_> {
    fn bytes(&mut self, bytes: &[u8]) {
        let (at, end) = (self.at, self.skip + self.out.len());
        let (from, to) = (at.max(self.skip), (at + bytes.len()).min(end));
        if from < to {
            self.out[from - self.skip..to - self.skip].copy_from_slice(&bytes[from - at..to - at]);
        }
        self.at += bytes.len();
    }

    fn words(&mut self, len: usize, read: impl Fn(usize) -> u16) {
        let start = self.at;
        let first = (self.skip.saturating_sub(start) / 2).min(len);
        let end = self.skip + self.out.len();
        let last = end.saturating_sub(start).div_ceil(2).min(len);
        for i in first..last {
            self.at = start + 2 * i;
            self.bytes(&read(i).to_le_bytes());
        }
        self.at = start + 2 * len;
    }

    fn section(&mut self, id: u16, len: usize, body: impl FnOnce(&mut Self)) {
        let end = self.at + 4 + len.next_multiple_of(4);
        if end > self.skip && self.at < self.skip + self.out.len() {
            self.bytes(&id.to_le_bytes());
            self.bytes(&(len as u16).to_le_bytes());
            let start = self.at;
            body(self);
            debug_assert_eq!(self.at - start, len);
            self.bytes(&[0; 3][..end - self.at]);
        }
        self.at = end;
    }
}

/// The length without trailing padding.
fn trimmed<T: PartialEq>(values: &[T], padding: T) -> usize {
    let mut len = values.len();
    while len > 0 && values[len - 1] == padding {
        len -= 1;
    }
    len
}

/// Compares words because the unused end of a table is long.
fn trimmed_zeros(bytes: &[u8]) -> usize {
    let (words, rest) = bytes.as_chunks::<4>();
    let tail = trimmed(rest, 0);
    if tail > 0 {
        return words.len() * 4 + tail;
    }
    let mut len = words.len();
    while len > 0 && u32::from_ne_bytes(words[len - 1]) == 0 {
        len -= 1;
    }
    trimmed(&bytes[..len * 4], 0)
}

/// Used lengths of the tables that lose their padding. Reuse it to encode a record in parts.
pub struct RecordLayout {
    multi: usize,
    macros: usize,
    colors: usize,
    chords: usize,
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
        self.encode_laid_out(&self.record_layout(), skip, out)
    }

    pub fn record_layout(&self) -> RecordLayout {
        let features = self.board().features;
        let rows = self.tables.chords[1..].as_chunks::<9>().0;
        RecordLayout {
            multi: if features.multi {
                trimmed(&self.tables.multi_actions, u16::MAX)
            } else {
                0
            },
            macros: if features.macros {
                trimmed_zeros(&self.tables.macros)
            } else {
                0
            },
            colors: if features.lighting {
                trimmed_zeros(self.tables.colors.packed())
            } else {
                0
            },
            chords: if features.chords {
                1 + 9 * trimmed(rows, EMPTY_ROW)
            } else {
                0
            },
        }
    }

    /// Like `encode_part` for a model that has not changed since `layout` was taken.
    pub fn encode_laid_out(&self, layout: &RecordLayout, skip: usize, out: &mut [u8]) -> usize {
        let features = self.board().features;
        let schema = self.schema();
        let mut w = Writer { out, skip, at: 0 };
        // Multi-action entries first so keys decode against the aliases they were stored with.
        if features.multi {
            let actions = &self.tables.multi_actions[..layout.multi];
            w.section(MULTI_ACTIONS, actions.len() * 2, |b| {
                b.words(actions.len(), |i| actions[i]);
            });
        }
        w.section(KEYS, self.key_count() * 2, |b| {
            b.words(self.key_count(), |i| self.aliases.read(self.custom[i]))
        });
        if features.macros {
            let macros = &self.tables.macros[..layout.macros];
            w.section(MACROS, macros.len(), |b| b.bytes(macros));
        }
        if features.lighting {
            w.section(PALETTE, self.palette().len(), |b| b.bytes(self.palette()));
            let colors = &self.tables.colors.packed()[..layout.colors];
            w.section(PACKED_COLORS, colors.len(), |b| b.bytes(colors));
        }
        if features.chords {
            let chords = &self.tables.chords[..layout.chords];
            w.section(CHORDS, chords.len() * 2, |b| {
                b.words(chords.len(), |i| chords[i])
            });
        }
        if features.lighting {
            w.section(MODE, 1, |b| b.bytes(&[self.tables.mode]));
        }
        w.section(SETTINGS, setting_bytes(&schema), |b| {
            for &field in schema.fields() {
                let id = field as u8;
                let value = field.get(&self.settings);
                match field.range().1 {
                    0..=1 => b.bytes(&[id | if value != 0 { TRUE } else { 0 }]),
                    2..=255 => b.bytes(&[id | BYTE, value as u8]),
                    _ => {
                        let [lo, hi] = value.to_le_bytes();
                        b.bytes(&[id | WORD, lo, hi]);
                    }
                }
            }
        });
        w.section(LAYOUT, 4, |b| {
            // Keep the reserved first byte at 1 for compatibility with saved records.
            b.bytes(&[1, self.keyscan]);
            b.words(1, |_| self.default_layer);
        });
        w.section(LAYER_NAMES, LAYER_NAMES_COUNT * LAYER_NAME_BYTES, |b| {
            for name in &self.layer_names {
                b.bytes(name);
            }
        });
        #[cfg(feature = "screens")]
        if let Some(screens) = self.screens {
            w.section(SCREENS, screens.wire_len(), |b| {
                b.bytes(&screens.encode()[..screens.wire_len()])
            });
        }
        w.at
    }

    /// Loads a record over the defaults. Unknown sections are skipped, and values that fail
    /// validation keep their defaults. The engine applies everything on the next pass.
    pub fn decode_record(record: &[u8]) -> Result<Self, Rejected> {
        let mut model = Model::default();
        model.load_record(record)?;
        Ok(model)
    }

    #[cfg(not(target_os = "none"))]
    pub fn decode_record_for(
        board: &'static keyboards::Keyboard,
        record: &[u8],
    ) -> Result<Self, Rejected> {
        let mut model = Self::for_board(board);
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
                if at > record.len() {
                    return Err(Rejected);
                }
                if id == SETTINGS {
                    let mut rest = data;
                    while !rest.is_empty() {
                        let (id, value) = read_setting(&mut rest)?;
                        if load
                            && let Some(field) = Field::from_id(id)
                            && field.supported(self.board())
                        {
                            let _ = field.set(&mut self.settings, value);
                        }
                    }
                } else if load {
                    self.load_section(id, data);
                }
            }
        }
        self.mark_all();
        Ok(())
    }

    fn load_section(&mut self, id: u16, data: &[u8]) {
        let features = self.board().features;
        let fill = |dst: &mut [u8]| {
            let n = dst.len().min(data.len());
            dst[..n].copy_from_slice(&data[..n]);
        };
        match id {
            MULTI_ACTIONS if features.multi => {
                let mut values = words(data);
                for dst in &mut self.tables.multi_actions {
                    *dst = values.next().unwrap_or(u16::MAX);
                }
            }
            KEYS => {
                let mut keys = [0u16; keyboard_engine::geometry::CAPACITY.keys];
                let count = words(data)
                    .zip(keys[..self.key_count()].iter_mut())
                    .map(|(w, k)| *k = w)
                    .count();
                let _ = self.set_keys(0, &keys[..count]);
            }
            MACROS if features.macros => {
                self.tables.macros.fill(0);
                fill(&mut self.tables.macros);
            }
            PALETTE if features.lighting => fill(&mut self.tables.palette),
            PACKED_COLORS if features.lighting => self.tables.colors.load_packed(data),
            CHORDS if features.chords => {
                self.tables.chords[1..]
                    .as_chunks_mut::<9>()
                    .0
                    .fill(EMPTY_ROW);
                for (dst, word) in self.tables.chords.iter_mut().zip(words(data)) {
                    *dst = word;
                }
            }
            MODE if features.lighting => {
                if let Some(&mode) = data.first().filter(|&&m| features.supports_effect(m)) {
                    self.tables.mode = mode;
                }
            }
            LAYOUT => {
                if let [_, keyscan, lo, hi, ..] = *data {
                    self.keyscan = keyscan;
                    self.default_layer = u16::from_le_bytes([lo, hi]);
                }
            }
            #[cfg(feature = "screens")]
            SCREENS => self.screens = keyboard_screens::Screens::decode(data),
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
