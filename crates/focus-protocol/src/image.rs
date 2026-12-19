//! Host model of the Defy 2.6.0 EEPROM buffer. No physical addresses or flash operations.
use super::{Focus, LayerEdit, LightingEdits, NO_LAYER, SUPER, conversion, storage};

#[cfg(feature = "host-model")]
pub mod ble;
pub mod boot;
pub mod eeprom;
pub mod journal;
#[cfg(feature = "host-model")]
pub mod template;
#[cfg(any(test, feature = "settings-replay"))]
pub mod volume;
pub mod writer;

pub const SIZE: usize = 8192;
#[cfg(feature = "first-save")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Disabled,
    Ready,
    Pending,
    Verified,
    Loaded,
    Occupied,
    Mismatch,
    Failed,
}

#[cfg(feature = "first-save")]
impl SaveState {
    pub(super) fn reply(self) -> &'static str {
        match self {
            Self::Disabled => "disabled ",
            Self::Ready => "ready ",
            Self::Pending => "pending ",
            Self::Verified => "verified ",
            Self::Loaded => "loaded ",
            Self::Occupied => "occupied ",
            Self::Mismatch => "mismatch ",
            Self::Failed => "failed ",
        }
    }
}

#[cfg(feature = "first-save")]
pub async fn snapshot(
    focus: &mut Focus,
    data: &mut [u8; SIZE],
    pause: impl AsyncFn(),
) -> Result<(), Error> {
    data.fill(255);
    let mut step = Encoder::Start;
    while let Some(next) = step.advance(focus, data)? {
        step = next;
        pause().await;
    }
    Ok(())
}
pub const LAYOUT_CRC: u16 = storage::layout().1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Volatile,
    Saved,
    Loaded,
}

const VERSION: u8 = 1;
const ONLY_CUSTOM: u8 = 0x80;
const fn offset(slice: usize) -> usize {
    let mut pos = storage::HEADER as usize;
    let mut i = 0;
    while i < slice {
        pos += storage::SLICES[i] as usize;
        i += 1;
    }
    pos
}

const SUPERKEYS: usize = offset(1);
const FADE: usize = offset(2);
const IDLE: usize = offset(3);
const MOUSE: usize = offset(4);
const BATTERY: usize = offset(5);
const RF_POWER: usize = offset(6);
const KEYSCAN: usize = offset(8);
const BRIGHTNESS: usize = offset(9);
const KEYMAP: usize = offset(10);
const PALETTE: usize = offset(11);
const COLOURS: usize = offset(12);
const QUKEYS: usize = offset(13);
const ROLES: usize = offset(14);
const MACROS: usize = offset(15);
const COMBOS: usize = offset(storage::SLICES.len());
const AUTO_SHIFT: usize = COMBOS + 326;
const CAPS_WORD: usize = AUTO_SHIFT + 4;
const COMBO_VERSION: u8 = 2;
const _: () = assert!(CAPS_WORD + 4 == storage::layout().0 as usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    AlreadyOpen,
    InvalidMarker,
    Length,
    Version(u8),
    Unsealed,
    MissingExtensions,
    Layout(u16),
    Layer(u8),
    Field(&'static str),
}

fn word(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn header(data: &[u8], initialise: bool) -> Result<u8, Error> {
    if data.len() != SIZE {
        return Err(Error::Length);
    }
    let flags = match data[1] {
        VERSION => data[0],
        0xff if initialise => {
            if data[0] == 0xff {
                0
            } else {
                data[0]
            }
        }
        version => return Err(Error::Version(version)),
    };
    match word(data, 2) {
        LAYOUT_CRC => {}
        0xffff if initialise => {}
        0xffff => return Err(Error::Unsealed),
        crc => return Err(Error::Layout(crc)),
    }
    let layer = flags & !ONLY_CUSTOM;
    let layers = if flags & ONLY_CUSTOM == 0 { 12 } else { 10 };
    if layer >= layers && layer < NO_LAYER {
        return Err(Error::Layer(layer));
    }
    Ok(flags)
}

/// Initialise an undefined header and seal only an erased CRC. Payload bytes stay untouched.
pub fn seal(data: &mut [u8]) -> Result<(), Error> {
    let flags = header(data, true)?;
    data[0] = flags;
    data[1] = VERSION;
    data[2..4].copy_from_slice(&LAYOUT_CRC.to_le_bytes());
    Ok(())
}

enum Encoding {
    Byte,
    Word,
    Milliseconds,
}

use Encoding::*;

const FIELDS: &[(&str, usize, Encoding)] = &[
    ("led.fade", FADE, Byte),
    ("idleleds.true_sleep", IDLE, Byte),
    ("idleleds.true_sleep_time", IDLE + 4, Milliseconds),
    ("idleleds.time_limit", IDLE + 8, Milliseconds),
    ("idleleds.wireless", IDLE + 12, Milliseconds),
    ("mouse.speed", MOUSE, Byte),
    ("mouse.speedDelay", MOUSE + 1, Word),
    ("mouse.accelSpeed", MOUSE + 3, Byte),
    ("mouse.accelDelay", MOUSE + 4, Word),
    ("mouse.wheelSpeed", MOUSE + 6, Byte),
    ("mouse.wheelDelay", MOUSE + 7, Word),
    ("mouse.speedLimit", MOUSE + 9, Byte),
    ("wireless.battery.savingMode", BATTERY, Byte),
    ("wireless.rf.power", RF_POWER, Byte),
    ("led.brightness", BRIGHTNESS, Byte),
    ("led.brightnessUG", BRIGHTNESS + 1, Byte),
    ("led.brightness.wireless", BRIGHTNESS + 2, Byte),
    ("led.brightnessUG.wireless", BRIGHTNESS + 3, Byte),
    ("qukeys.holdTimeout", QUKEYS, Word),
    ("qukeys.overlapThreshold", QUKEYS + 2, Byte),
    ("qukeys.minimumHoldTime", QUKEYS + 3, Byte),
    ("qukeys.minimumPriorInterval", QUKEYS + 4, Byte),
    ("superkeys.waitfor", ROLES + 6, Word),
    ("superkeys.holdstart", ROLES + 8, Word),
    ("superkeys.repeat", ROLES + 10, Byte),
    ("superkeys.overlap", ROLES + 11, Byte),
    ("superkeys.timeout", ROLES + 12, Word),
    ("combos.window", COMBOS, Word),
    ("combos.idleTime", COMBOS + 4, Word),
    ("autoshift.timeout", AUTO_SHIFT, Word),
    ("autoshift.enabled", AUTO_SHIFT + 2, Byte),
    ("capsword.timeout", CAPS_WORD, Word),
    ("capsword.enabled", CAPS_WORD + 2, Byte),
    ("capsword.continuation", CAPS_WORD + 3, Byte),
];

const SCALAR_INDICES: [usize; FIELDS.len()] = {
    let mut indices = [0; FIELDS.len()];
    let mut i = 0;
    while i < FIELDS.len() {
        indices[i] = super::Settings::scalar_index(FIELDS[i].0);
        i += 1;
    }
    indices
};

pub fn backup_commands() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map(|field| field.0).chain([
        "keymap.custom",
        "keymap.onlyCustom",
        "settings.defaultLayer",
        "combos.map",
        "superkeys.map",
        "macros.map",
        "palette",
        "colormap.map",
        "wireless.rf.channelHop",
    ])
}

/// Overlay committed settings, preserving unrelated slices and padding.
pub fn save(focus: &mut Focus, data: &mut [u8]) -> Result<(), Error> {
    encode(focus, data)?;
    focus.image_state = State::Saved;
    focus.image_commit = false;
    Ok(())
}

fn encode(focus: &mut Focus, data: &mut [u8]) -> Result<(), Error> {
    let mut step = Encoder::Start;
    while let Some(next) = step.advance(focus, data)? {
        step = next;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Encoder {
    Start,
    Scalars(usize),
    Keymap(usize),
    Superkeys(usize),
    Palette,
    Colours(usize),
    Macros(usize),
    Combos(usize),
}

#[derive(Clone, Copy)]
pub(super) struct Fields<'a> {
    pub(super) settings: &'a super::Settings,
    pub(super) custom: &'a [u16; 800],
    pub(super) default_layer: u16,
    pub(super) only_custom: bool,
    pub(super) keyscan: u8,
}

pub struct Read<'a> {
    pub(super) fields: Fields<'a>,
    pub(super) commit: &'a mut bool,
}

impl Encoder {
    fn advance(self, focus: &mut Focus, data: &mut [u8]) -> Result<Option<Self>, Error> {
        if matches!(self, Self::Start) && focus.remap_step() {
            return Ok(Some(Self::Start));
        }
        self.encode(
            Fields {
                settings: &focus.model.settings,
                custom: &focus.model.custom,
                default_layer: focus.model.default_layer,
                only_custom: focus.model.only_custom,
                keyscan: focus.model.keyscan,
            },
            data,
        )
    }

    fn encode(self, focus: Fields<'_>, data: &mut [u8]) -> Result<Option<Self>, Error> {
        let settings = focus.settings;
        let next = match self {
            Self::Start => {
                seal(data)?;
                data[0] =
                    focus.default_layer as u8 | if focus.only_custom { ONLY_CUSTOM } else { 0 };
                data[KEYSCAN] = focus.keyscan;
                data[BRIGHTNESS + 4] = 0;
                Self::Scalars(0)
            }
            Self::Scalars(start) => {
                let end = (start + 4).min(FIELDS.len());
                for ((_, at, encoding), &index) in
                    FIELDS[start..end].iter().zip(&SCALAR_INDICES[start..end])
                {
                    let value = settings.scalar_at(index);
                    match encoding {
                        Byte => data[*at] = value as u8,
                        Word => data[*at..at + 2].copy_from_slice(&value.to_le_bytes()),
                        Milliseconds => data[*at..at + 4]
                            .copy_from_slice(&(u32::from(value) * 1000).to_le_bytes()),
                    }
                }
                if end == FIELDS.len() {
                    settings.repairs.apply(data);
                    Self::Keymap(0)
                } else {
                    Self::Scalars(end)
                }
            }
            Self::Keymap(start) => {
                let end = (start + 64).min(focus.custom.len());
                for (bytes, key) in data[KEYMAP + start * 2..KEYMAP + end * 2]
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(&focus.custom[start..end])
                {
                    bytes.copy_from_slice(&key.to_be_bytes());
                }
                if end == focus.custom.len() {
                    Self::Superkeys(0)
                } else {
                    Self::Keymap(end)
                }
            }
            Self::Superkeys(start) => {
                let end = (start + 64).min(settings.superkeys.len());
                for (bytes, action) in data[SUPERKEYS + start * 2..SUPERKEYS + end * 2]
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(&settings.superkeys[start..end])
                {
                    bytes.copy_from_slice(&action.to_le_bytes());
                }
                if end == settings.superkeys.len() {
                    Self::Palette
                } else {
                    Self::Superkeys(end)
                }
            }
            Self::Palette => {
                for (byte, component) in data[PALETTE..COLOURS].iter_mut().zip(&settings.palette) {
                    *byte = !component;
                }
                Self::Colours(0)
            }
            Self::Colours(start) => {
                let end = (start + 64).min(QUKEYS - COLOURS);
                for (byte, pair) in data[COLOURS + start..COLOURS + end]
                    .iter_mut()
                    .zip(settings.colors[start * 2..end * 2].as_chunks::<2>().0)
                {
                    *byte = (pair[0] << 4) | pair[1];
                }
                if end == QUKEYS - COLOURS {
                    Self::Macros(0)
                } else {
                    Self::Colours(end)
                }
            }
            Self::Macros(start) => {
                let end = (start + 256).min(settings.macros.len());
                data[MACROS + start..MACROS + end].copy_from_slice(&settings.macros[start..end]);
                if end == settings.macros.len() {
                    Self::Combos(0)
                } else {
                    Self::Macros(end)
                }
            }
            Self::Combos(start) => {
                data[COMBOS + 2] = settings.combos[0] as u8;
                data[COMBOS + 3] = COMBO_VERSION;
                let entries = settings.combos[1..].as_chunks::<9>().0;
                let end = (start + 8).min(entries.len());
                for (bytes, entry) in data[COMBOS + 6..AUTO_SHIFT].as_chunks_mut::<10>().0
                    [start..end]
                    .iter_mut()
                    .zip(&entries[start..end])
                {
                    for (byte, value) in bytes[..8].iter_mut().zip(entry) {
                        *byte = *value as u8;
                    }
                    bytes[8..].copy_from_slice(&entry[8].to_le_bytes());
                }
                if end == entries.len() {
                    return Ok(None);
                }
                Self::Combos(end)
            }
        };
        Ok(Some(next))
    }
}

/// Decode into a fresh session. No partial state is returned on validation failure.
pub fn restore(data: &[u8]) -> Result<Focus, Error> {
    decode(data, false)
}

#[cfg(feature = "first-save")]
pub fn restore_at_boot(focus: &mut Focus, data: &[u8; SIZE]) -> Result<(), Error> {
    journal::validate(data)?;
    *focus = Focus::default();
    if let Err(error) = load_fresh(focus, data, false) {
        *focus = Focus::default();
        return Err(error);
    }
    Ok(())
}

/// Only use with independently identified legacy backups. Interrupted writes can look identical.
pub fn restore_legacy(data: &[u8]) -> Result<Focus, Error> {
    decode(data, true)
}

fn decode(data: &[u8], allow_legacy: bool) -> Result<Focus, Error> {
    let mut focus = Focus::default();
    load_fresh(&mut focus, data, allow_legacy)?;
    Ok(focus)
}

fn decode_scalar(data: &[u8], index: usize) -> Result<u16, Error> {
    let (name, at, encoding) = &FIELDS[index];
    match encoding {
        Byte => Ok(data[*at].into()),
        Word => Ok(word(data, *at)),
        Milliseconds => {
            let ms = u32::from_le_bytes(data[*at..at + 4].try_into().unwrap());
            if !ms.is_multiple_of(1000) {
                return Err(Error::Field(name));
            }
            u16::try_from(ms / 1000).map_err(|_| Error::Field(name))
        }
    }
}

fn load_fresh(focus: &mut Focus, data: &[u8], allow_legacy: bool) -> Result<(), Error> {
    let flags = header(data, false)?;
    let default_layer = flags & !ONLY_CUSTOM;
    let layer = if default_layer < NO_LAYER {
        default_layer
    } else {
        0
    };
    focus.image_state = State::Loaded;
    focus.model.default_layer = default_layer.into();
    focus.model.only_custom = flags & ONLY_CUSTOM != 0;
    focus.active = 1 << layer;
    focus.layer = layer;
    focus.layer_edit = Some(LayerEdit::Move(layer));
    focus.model.keyscan = data[KEYSCAN];
    focus.model.keymap_dirty = true;
    focus.model.combo_dirty = true;
    focus.model.role_map_dirty = true;
    focus.model.role_dirty = true;
    focus.model.pointer_dirty = true;
    focus.model.idle_dirty = true;
    focus.model.shift_dirty = true;
    focus.model.macro_dirty = true;
    focus.model.lighting = LightingEdits {
        palette: true,
        colors: true,
        brightness: true,
        mode: true,
    };
    let settings = &mut focus.model.settings;
    if data[BRIGHTNESS + 4] != 0 {
        return Err(Error::Field("led.brightness"));
    }
    let appended = !data[COMBOS..CAPS_WORD + 4].iter().all(|&b| b == 0xff);
    if !appended && !allow_legacy {
        return Err(Error::MissingExtensions);
    }
    if !appended && data[ROLES + 8..ROLES + 12] == [0xff; 4] {
        return Err(Error::Field("superkeys.holdstart"));
    }
    for (index, (name, at, _)) in FIELDS.iter().enumerate() {
        if !appended && *at >= COMBOS {
            continue;
        }
        let value = decode_scalar(data, index)?;
        if !settings.restore_scalar(SCALAR_INDICES[index], value) {
            return Err(Error::Field(name));
        }
    }
    for (index, key) in focus.model.custom.iter_mut().enumerate() {
        *key = word(data, KEYMAP + index * 2).swap_bytes();
        focus.model.transparency.set(index, *key);
        if conversion::is_qukey(*key) || (SUPER..=54107).contains(key) {
            focus.model.role_end = index + 1;
        }
    }
    for (i, action) in settings.superkeys.iter_mut().enumerate() {
        *action = word(data, SUPERKEYS + i * 2);
    }
    focus.model.aliases.rebuild(&settings.superkeys);
    for (component, byte) in settings.palette.iter_mut().zip(&data[PALETTE..COLOURS]) {
        *component = !byte;
    }
    for (pair, byte) in settings
        .colors
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(&data[COLOURS..QUKEYS])
    {
        pair.copy_from_slice(&[byte >> 4, byte & 15]);
    }
    settings.refresh_theme(layer);
    settings.macros.copy_from_slice(&data[MACROS..COMBOS]);
    if appended {
        if data[COMBOS + 3] != COMBO_VERSION {
            return Err(Error::Field("combos.version"));
        }
        let combos = &mut settings.combos;
        if data[COMBOS + 2] > 32 {
            return Err(Error::Field("combos.map"));
        }
        combos[0] = data[COMBOS + 2].into();
        for (entry, bytes) in combos[1..]
            .as_chunks_mut::<9>()
            .0
            .iter_mut()
            .zip(data[COMBOS + 6..AUTO_SHIFT].as_chunks::<10>().0)
        {
            if bytes[..6].iter().any(|&p| p >= 80 && p != 255) {
                return Err(Error::Field("combos.map"));
            }
            for (value, byte) in entry[..8].iter_mut().zip(bytes) {
                *value = (*byte).into();
            }
            entry[8] = word(bytes, 8);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
