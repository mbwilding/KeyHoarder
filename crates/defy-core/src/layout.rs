use crate::hid::{ConsumerKey, Key as KeyCode, Key::*};
use defy_protocol::ROWS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layer {
    #[default]
    Qwerty,
    Numpad,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    None,
    Trans,
    Key(KeyCode),
    Consumer(ConsumerKey),
    NextEffect,
    Qwerty,
}

use Action::{Consumer, Key as K, NextEffect, None as No, Qwerty, Trans};

type Layout = [[Action; 16]; ROWS];

const VOL_UP: Action = Consumer(ConsumerKey::VolumeUp);
const VOL_DOWN: Action = Consumer(ConsumerKey::VolumeDown);

// HID usages in matrix order after expanding PER_KEY_DATA_STACKED for Defy 2.6.0.
#[rustfmt::skip]
const QWERTY: Layout = [
    [K(Esc),       K(N1),   K(N2),        K(N3),     K(N4),    K(N5),    K(N6),    No,        No,       K(N7),   K(N8),   K(N9),         K(N0),      K(Minus),     K(Equal),    K(Backspace)],
    [K(Tab),       K(Q),    K(W),         K(E),      K(R),     K(T),     VOL_UP,   No,        No,       K(Y),    K(U),    K(I),          K(O),       K(P),         K(LBracket), K(RBracket)],
    [K(CapsLock),  K(A),    K(S),         K(D),      K(F),     K(G),     VOL_DOWN, No,        No,       K(H),    K(J),    K(KeyCode::K), K(L),       K(Semicolon), K(Quote),    K(RShift)],
    [K(Backslash), K(Z),    K(X),         K(C),      K(V),     K(B),     No,       No,        No,       No,      K(N),    K(M),          K(Comma),   K(Dot),       K(Slash),    K(RShift)],
    [K(LCtrl),     K(LGui), K(Backspace), K(Delete), K(Space), K(Enter), K(LAlt),  K(LShift), K(Right), K(Down), K(Left), K(Enter),      NextEffect, K(Home),      K(Up),       K(End)],
];

#[rustfmt::skip]
const NUMPAD: Layout = [
    [K(Esc),      K(F1),        K(F2),   K(F3),    K(F4),     K(F5),    K(F6),        No,       No,       K(F7),      K(F8),     K(F9),  K(F10), K(F11),        K(F12),  K(Backspace)],
    [K(Tab),      No,           K(Up),   No,       No,        No,       No,           No,       No,       K(KpMinus), K(N7),     K(N8),  K(N9),  K(KpDivide),   No,      K(Enter)],
    [K(CapsLock), K(Left),      K(Down), K(Right), No,        No,       No,           No,       No,       K(KpPlus),  K(N4),     K(N5),  K(N6),  K(KpMultiply), No,      K(Backslash)],
    [K(LShift),   K(Backslash), No,      No,       No,        No,       No,           No,       No,       No,         K(KpDot),  K(N1),  K(N2),  K(N3),         K(Up),   K(RShift)],
    [K(LCtrl),    K(LGui),      K(LAlt), K(Space), K(Delete), K(Enter), K(Backspace), K(Space), K(Right), K(RCtrl),   K(Delete), Qwerty, K(N0),  K(Space),      K(Left), K(Down)],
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
            Self::Key(key) => key as u16,
            Consumer(usage) => 0x4800 | usage as u16,
            NextEffect => 0x4300,
            Qwerty => 0x4454,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_defaults_use_kaleidoscope_key_codes() {
        assert_eq!(default_code(0), 0x29);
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
        assert_eq!(Layer::Qwerty.action(4, 4), K(Space));
        assert_eq!(Layer::Qwerty.action(4, 7), K(LShift));
        assert_eq!(Layer::Qwerty.action(4, 8), K(Right));
        assert_eq!(Layer::Qwerty.action(4, 12), NextEffect);
        assert_eq!(Layer::Numpad.action(4, 11), Qwerty);
        assert_eq!(Layer::Numpad.action(4, 12), K(N0));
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
