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
pub fn default_code(index: usize) -> u16 {
    keyboards::DYGMA_DEFY.factory_code(index)
}

/// Writes the factory palette of `keyboard.toml` as RGBW bytes.
pub fn default_palette(out: &mut [u8]) {
    for (out, colour) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(keyboards::DYGMA_DEFY.palette)
    {
        *out = *colour;
    }
}

/// Writes the factory colour maps of `keyboard.toml`, a palette entry per LED and layer.
pub fn default_colors(out: &mut [u8]) {
    let board = &keyboards::DYGMA_DEFY;
    let lit = board.layers.len() * usize::from(board.leds);
    for (i, out) in out.iter_mut().enumerate().take(lit) {
        *out = board.factory_color(i);
    }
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
    fn focus_defaults_use_kaleidoscope_key_codes() {
        assert_eq!(default_code(0), 0x29);
        assert_eq!(Key(KeyboardVolumeUp).code(), 0x80);
        assert_eq!(Key(KeyboardVolumeDown).code(), 0x81);
        assert_eq!(default_code(22), 0x48e9);
        assert_eq!(default_code(38), 0x48ea);
        assert_eq!(default_code(76), 0x4300);
        assert_eq!(default_code(81), 0x3a);
        assert_eq!(default_code(155), 0x4454);
        assert_eq!(default_code(159), 0x51);
        assert_eq!(default_code(160), 0);
    }

    #[test]
    fn thumb_groups_follow_scanner_order() {
        let thumb = |column: usize| default_code(64 + column);
        assert_eq!(thumb(4), Key(Space).code());
        assert_eq!(thumb(7), Key(LShift).code());
        assert_eq!(thumb(8), Key(Right).code());
        assert_eq!(thumb(12), NextEffect.code());
        assert_eq!(
            default_code(80 + 64 + 11),
            MoveToLayer(Layer::Qwerty).code()
        );
        assert_eq!(default_code(80 + 64 + 12), Key(N0).code());
    }

    #[test]
    fn qwerty_has_seventy_positions_and_gaps_hold_no_key() {
        assert_eq!((0..80).filter(|&i| default_code(i) != 0).count(), 70);
        for layer in [0, 80] {
            assert_eq!(default_code(layer + 7), No.code());
            assert_eq!(default_code(layer + 3 * 16 + 9), No.code());
        }
    }

    #[test]
    fn lighting_defaults_come_from_the_manifest() {
        let mut palette = [0; 64];
        default_palette(&mut palette);
        assert_eq!(palette[..8], [0, 0, 0, 255, 255, 0, 0, 0]);
        let mut colors = [0; 1780];
        default_colors(&mut colors);
        assert_eq!(
            (colors[0], colors[70], colors[178 + 1], colors[2 * 178]),
            (0, 7, 13, 0)
        );
    }
}
