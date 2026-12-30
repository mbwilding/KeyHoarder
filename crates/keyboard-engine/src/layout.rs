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
    keys_for(&keyboards::BOARD)
}

pub const fn keys_for<const N: usize>(board: &keyboards::Keyboard) -> [u16; N] {
    let mut keys = [0; N];
    let mut i = 0;
    while i < crate::geometry::LAYERS * board.positions() {
        keys[i] = board.factory_code(i);
        i += 1;
    }
    keys
}

/// The factory palette of `keyboard.toml` as RGBW bytes.
pub const fn default_palette() -> [u8; crate::geometry::PALETTE_BYTES] {
    palette_for(&keyboards::BOARD)
}

pub const fn palette_for<const N: usize>(board: &keyboards::Keyboard) -> [u8; N] {
    let palette = board.palette;
    let mut out = [0; N];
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

    #[test]
    fn volume_keys_use_keyboard_codes() {
        assert_eq!(Key(KeyboardVolumeUp).code(), 0x80);
        assert_eq!(Key(KeyboardVolumeDown).code(), 0x81);
    }
}
