use crate::geometry::ROWS;
use crate::hid::{Key as KeyCode, Key::*};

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
use Layer::Qwerty;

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

type Layout = [[Action; 16]; ROWS];

// HID usages in matrix order after expanding PER_KEY_DATA_STACKED for Defy 2.6.0.
#[rustfmt::skip]
const QWERTY: Layout = [
    [Key(Esc),       Key(N1),   Key(N2),        Key(N3),     Key(N4),    Key(N5),    Key(N6),         No,          No,         Key(N7),   Key(N8),   Key(N9),    Key(N0),    Key(Minus),     Key(Equal),    Key(Backspace)],
    [Key(Tab),       Key(Q),    Key(W),         Key(E),      Key(R),     Key(T),     Key(VolumeUp),   No,          No,         Key(Y),    Key(U),    Key(I),     Key(O),     Key(P),         Key(LBracket), Key(RBracket)],
    [Key(CapsLock),  Key(A),    Key(S),         Key(D),      Key(F),     Key(G),     Key(VolumeDown), No,          No,         Key(H),    Key(J),    Key(K),     Key(L),     Key(Semicolon), Key(Quote),    Key(RShift)],
    [Key(Backslash), Key(Z),    Key(X),         Key(C),      Key(V),     Key(B),     No,              No,          No,         No,        Key(N),    Key(M),     Key(Comma), Key(Dot),       Key(Slash),    Key(RShift)],
    [Key(LCtrl),     Key(LGui), Key(Backspace), Key(Delete), Key(Space), Key(Enter), Key(LAlt),       Key(LShift), Key(Right), Key(Down), Key(Left), Key(Enter), NextEffect, Key(Home),      Key(Up),       Key(End)],
];

#[rustfmt::skip]
const NUMPAD: Layout = [
    [Key(Esc),      Key(F1),        Key(F2),   Key(F3),    Key(F4),     Key(F5),    Key(F6),        No,         No,         Key(F7),      Key(F8),     Key(F9),             Key(F10), Key(F11),        Key(F12),  Key(Backspace)],
    [Key(Tab),      No,             Key(Up),   No,         No,          No,         No,             No,         No,         Key(KpMinus), Key(N7),     Key(N8),             Key(N9),  Key(KpDivide),   No,        Key(Enter)],
    [Key(CapsLock), Key(Left),      Key(Down), Key(Right), No,          No,         No,             No,         No,         Key(KpPlus),  Key(N4),     Key(N5),             Key(N6),  Key(KpMultiply), No,        Key(Backslash)],
    [Key(LShift),   Key(Backslash), No,        No,         No,          No,         No,             No,         No,         No,           Key(KpDot),  Key(N1),             Key(N2),  Key(N3),         Key(Up),   Key(RShift)],
    [Key(LCtrl),    Key(LGui),      Key(LAlt), Key(Space), Key(Delete), Key(Enter), Key(Backspace), Key(Space), Key(Right), Key(RCtrl),   Key(Delete), MoveToLayer(Qwerty), Key(N0),  Key(Space),      Key(Left), Key(Down)],
];

impl Layer {
    pub fn action(self, row: usize, column: usize) -> Action {
        let layout = match self {
            Self::Qwerty => &QWERTY,
            Self::Numpad => &NUMPAD,
        };
        layout
            .get(row)
            .and_then(|r| r.get(column))
            .copied()
            .unwrap_or(Action::None)
    }
}

pub fn default_code(index: usize) -> u16 {
    let layer = match index {
        0..80 => Layer::Qwerty,
        80..160 => Layer::Numpad,
        _ => return 0,
    };
    layer.action(index % 80 / 16, index % 16).code()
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
        assert_eq!(Layer::Qwerty.action(4, 4), Key(Space));
        assert_eq!(Layer::Qwerty.action(4, 7), Key(LShift));
        assert_eq!(Layer::Qwerty.action(4, 8), Key(Right));
        assert_eq!(Layer::Qwerty.action(4, 12), NextEffect);
        assert_eq!(Layer::Numpad.action(4, 11), MoveToLayer(Qwerty));
        assert_eq!(Layer::Numpad.action(4, 12), Key(N0));
    }

    #[test]
    fn qwerty_has_seventy_positions_and_no_out_of_bounds_actions() {
        assert_eq!(
            QWERTY.iter().flatten().filter(|&&key| key != No).count(),
            70
        );
        for layer in [Layer::Qwerty, Layer::Numpad] {
            assert_eq!(layer.action(0, 7), No);
            assert_eq!(layer.action(3, 9), No);
            assert_eq!(layer.action(5, 0), No);
            assert_eq!(layer.action(0, 16), No);
        }
    }
}
