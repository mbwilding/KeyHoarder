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
    Key(u8),
    Consumer(u16),
    NextEffect,
    Qwerty,
}

use Action::{Consumer, Key as K, NextEffect, None as X, Qwerty};

// HID usages in matrix order after expanding PER_KEY_DATA_STACKED for Defy 2.6.0.
#[rustfmt::skip]
const QWERTY: [[Action; 16]; 5] = [
    [K(0x29), K(0x1e), K(0x1f), K(0x20), K(0x21), K(0x22), K(0x23),        X, X, K(0x24), K(0x25), K(0x26), K(0x27), K(0x2d), K(0x2e), K(0x2a)],
    [K(0x2b), K(0x14), K(0x1a), K(0x08), K(0x15), K(0x17), Consumer(0xe9), X, X, K(0x1c), K(0x18), K(0x0c), K(0x12), K(0x13), K(0x2f), K(0x30)],
    [K(0x39), K(0x04), K(0x16), K(0x07), K(0x09), K(0x0a), Consumer(0xea), X, X, K(0x0b), K(0x0d), K(0x0e), K(0x0f), K(0x33), K(0x34), K(0xe5)],
    [K(0x31), K(0x1d), K(0x1b), K(0x06), K(0x19), K(0x05), X,              X, X, X,       K(0x11), K(0x10), K(0x36), K(0x37), K(0x38), K(0xe5)],
    [K(0xe0), K(0xe3), K(0x2a), K(0x4c), K(0x2c), K(0x28), K(0xe2), K(0xe1), K(0x4f), K(0x51), K(0x50), K(0x28), NextEffect, K(0x4a), K(0x52), K(0x4d)],
];

#[rustfmt::skip]
const NUMPAD: [[Action; 16]; 5] = [
    [K(0x29), K(0x3a), K(0x3b), K(0x3c), K(0x3d), K(0x3e), K(0x3f), X, X, K(0x40), K(0x41), K(0x42), K(0x43), K(0x44), K(0x45), K(0x2a)],
    [K(0x2b), X,       K(0x52), X,       X,       X,       X,       X, X, K(0x56), K(0x24), K(0x25), K(0x26), K(0x54), X,       K(0x28)],
    [K(0x39), K(0x50), K(0x51), K(0x4f), X,       X,       X,       X, X, K(0x57), K(0x21), K(0x22), K(0x23), K(0x55), X,       K(0x31)],
    [K(0xe1), K(0x31), X,       X,       X,       X,       X,       X, X, X,       K(0x63), K(0x1e), K(0x1f), K(0x20), K(0x52), K(0xe5)],
    [K(0xe0), K(0xe3), K(0xe2), K(0x2c), K(0x4c), K(0x28), K(0x2a), K(0x2c), K(0x4f), K(0xe4), K(0x4c), Qwerty, K(0x27), K(0x2c), K(0x50), K(0x51)],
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
    match layer.action(index % 80 / 16, index % 16) {
        X => 0,
        K(key) => key.into(),
        Consumer(usage) => 0x4800 | usage,
        NextEffect => 0x4300,
        Qwerty => 0x4454,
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
        assert_eq!(Layer::Qwerty.action(4, 4), K(0x2c));
        assert_eq!(Layer::Qwerty.action(4, 7), K(0xe1));
        assert_eq!(Layer::Qwerty.action(4, 8), K(0x4f));
        assert_eq!(Layer::Qwerty.action(4, 12), NextEffect);
        assert_eq!(Layer::Numpad.action(4, 11), Qwerty);
        assert_eq!(Layer::Numpad.action(4, 12), K(0x27));
    }

    #[test]
    fn qwerty_has_seventy_positions_and_no_out_of_bounds_actions() {
        assert_eq!(QWERTY.iter().flatten().filter(|&&key| key != X).count(), 70);
        for layer in [Layer::Qwerty, Layer::Numpad] {
            assert_eq!(layer.action(0, 7), X);
            assert_eq!(layer.action(3, 9), X);
            assert_eq!(layer.action(5, 0), X);
            assert_eq!(layer.action(0, 16), X);
        }
    }
}
