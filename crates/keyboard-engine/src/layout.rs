use crate::hid::Key as KeyCode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Layer {
    #[default]
    Qwerty = 0,
    Numpad = 1,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    None,
    Trans,
    Key(KeyCode),
    NextEffect,
    PreviousEffect,
    ToggleLeds,
    MoveToLayer(Layer),
    ToggleLayer(Layer),
    MomentaryLayer(Layer),
}

use Action::{Key, MoveToLayer, NextEffect, None as No, Trans};

pub(crate) const TOGGLE: u16 = 0x4400;
pub(crate) const SHIFT: u16 = TOGGLE + 42;
pub(crate) const MOVE: u16 = SHIFT + 42;

#[derive(Clone, Copy)]
pub(crate) enum LayerAction {
    Toggle(u8),
    Shift(u8),
    Previous,
    Next,
    Move(u8),
}

impl LayerAction {
    pub(crate) fn decode(code: u16) -> Option<Self> {
        const PREVIOUS: u16 = SHIFT + 33;
        const NEXT: u16 = SHIFT + 34;
        Some(match code {
            PREVIOUS => Self::Previous,
            NEXT => Self::Next,
            MOVE..=0x44ff => Self::Move((code - MOVE) as u8),
            SHIFT..MOVE => Self::Shift((code - SHIFT) as u8),
            TOGGLE..SHIFT => Self::Toggle((code - TOGGLE) as u8),
            _ => return None,
        })
    }
}

/// The factory key code at an index counted across the layers of `keyboard.toml`.
pub const fn default_code(index: usize) -> u16 {
    keyboards::BOARD.factory_code(index)
}

/// The factory key table of `keyboard.toml`.
pub const fn default_keys() -> [u16; crate::geometry::KEYS] {
    let mut keys = [0; crate::geometry::KEYS];
    let mut i = 0;
    while i < keys.len() {
        keys[i] = default_code(i);
        i += 1;
    }
    keys
}

/// The factory palette of `keyboard.toml` as RGBW bytes.
pub const fn default_palette() -> [u8; crate::geometry::PALETTE_BYTES] {
    let palette = keyboards::BOARD.palette;
    let mut out = [0; crate::geometry::PALETTE_BYTES];
    let mut i = 0;
    while i < out.len() && i / 4 < palette.len() {
        out[i] = palette[i / 4][i % 4];
        i += 1;
    }
    out
}

impl Action {
    pub const fn code(self) -> u16 {
        match self {
            No => 0,
            Trans => 0xffff,
            Key(key) => key as u16,
            NextEffect => 0x4300,
            Self::PreviousEffect => 0x4301,
            Self::ToggleLeds => 0x4302,
            MoveToLayer(layer) => MOVE + layer as u16,
            Self::ToggleLayer(layer) => TOGGLE + layer as u16,
            Self::MomentaryLayer(layer) => SHIFT + layer as u16,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Key::*;

    const DEFY: bool = matches!(keyboards::BOARD.model.as_bytes(), b"defy");

    #[test]
    fn volume_keys_use_keyboard_codes() {
        assert_eq!(Key(KeyboardVolumeUp).code(), 0x80);
        assert_eq!(Key(KeyboardVolumeDown).code(), 0x81);
    }

    #[test]
    fn defy_defaults_use_kaleidoscope_key_codes() {
        if !DEFY {
            return;
        }
        assert_eq!(default_code(0), 0x29);
        assert_eq!(default_code(181), 0x5ce9);
        assert_eq!(default_code(197), 0x5cea);
        assert_eq!(default_code(38), 0x4300);
        assert_eq!(default_code(161), 0x3a);
        assert_eq!(default_code(76), 0xc00a);
        assert_eq!(default_code(115), 0x51);
        assert_eq!(default_code(240), No.code());
    }

    #[test]
    fn defy_thumb_groups_follow_scanner_order() {
        if !DEFY {
            return;
        }
        let thumb = |column: usize| default_code(64 + column);
        assert_eq!(thumb(2), Key(Space).code());
        assert_eq!(thumb(1), SHIFT + 2);
        assert_eq!(thumb(8), hid_reports::names::BLUETOOTH_PAIRING);
        assert_eq!(thumb(15), 0xd25c);
        assert_eq!(default_code(80 + 64 + 12), Trans.code());
        assert_eq!(default_code(80 + 64 + 13), Key(Kp0).code());
    }

    #[test]
    fn defy_base_has_two_unassigned_thumb_keys_and_ten_gaps() {
        if !DEFY {
            return;
        }
        assert_eq!((0..80).filter(|&i| default_code(i) != 0).count(), 68);
        assert_eq!([default_code(70), default_code(71)], [0; 2]);
        for layer in [0, 80] {
            assert_eq!(default_code(layer + 7), No.code());
            assert_eq!(default_code(layer + 3 * 16 + 9), No.code());
        }
    }

    #[test]
    fn defy_lighting_defaults_come_from_the_manifest() {
        if !DEFY {
            return;
        }
        let palette = default_palette();
        assert_eq!(palette[..8], [255, 196, 0, 0, 0, 254, 24, 0]);
        let colors = crate::lighting::ColorMap::factory();
        assert_eq!(
            [0, 70, 178 + 1, 2 * 178].map(|i| colors.get(i).unwrap()),
            [10, 4, 12, 4]
        );
    }
}
