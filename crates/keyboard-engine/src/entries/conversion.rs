use super::{LAYER, MODIFIER};
use crate::{
    hid::Key,
    layout::{MOVE, SHIFT},
};

const LAST: u16 = LAYER + (8 << 8);
const FIRST_MOD: u16 = Key::LCtrl as u16;
const LAST_MOD: u16 = Key::RGui as u16;

fn modifier(action: u16) -> bool {
    (FIRST_MOD..=LAST_MOD).contains(&(action & 0xff))
}

pub fn is_tap_hold(code: u16) -> bool {
    (MODIFIER..=LAST).contains(&code)
}

pub(crate) fn registered([tap, hold, a, b, c]: [u16; 5]) -> Option<u16> {
    if [tap, hold].into_iter().any(|code| {
        hid_reports::names::DESKTOP_ACTIONS.contains(&code)
            || hid_reports::names::bluetooth_action(code).is_some()
    }) {
        return None;
    }
    if tap == 1 || hold == 1 || [a, b, c] != [1; 3] || (MOVE..MOVE + 10).contains(&tap) {
        return None;
    }
    let base = if modifier(hold) {
        let side = if hold & 0x100 != 0 { 4 } else { 0 };
        let index = ((hold & 0xff) - FIRST_MOD) | side;
        MODIFIER + (index << 8)
    } else if (SHIFT..SHIFT + 10).contains(&hold) {
        // Layer holds must be momentary. Layer locks have no tap hold encoding.
        LAYER + ((hold - SHIFT) << 8)
    } else {
        return None;
    };
    let flagged = if tap > 0xff { 0x80 } else { 0 };
    Some(base + flagged + (tap & 0x7f))
}

pub(crate) fn encode(actions: [u16; 5]) -> Option<u16> {
    if modifier(actions[0]) {
        return None;
    }
    registered(actions)
}

pub(crate) fn decode(code: u16, flags: [u8; 2]) -> Option<[u16; 2]> {
    if !is_tap_hold(code) {
        return None;
    }
    let (offset, hold) = if code < LAYER {
        let offset = code - MODIFIER;
        let index = offset >> 8;
        let usage = if index < 8 { FIRST_MOD + index } else { 0 };
        (offset, usage | (u16::from(flags[1]) << 8))
    } else {
        let offset = code - LAYER;
        (offset, SHIFT + (offset >> 8))
    };
    Some([(offset & 0x7f) | (u16::from(flags[0]) << 8), hold])
}

#[cfg(test)]
mod tests {
    use super::*;
    use Key::*;

    #[test]
    fn desktop_and_bluetooth_codes_cannot_alias_packed_taps_or_modifiers() {
        for code in hid_reports::names::DESKTOP_ACTIONS
            .into_iter()
            .chain(hid_reports::names::BLUETOOTH_KEYS)
        {
            assert!(!is_tap_hold(code));
            assert_eq!(registered([code, LCtrl as u16, 1, 1, 1]), None);
            assert_eq!(registered([A as u16, code, 1, 1, 1]), None);
        }
    }

    #[test]
    fn modifier_holds_preserve_both_sides_and_the_ninth_bit() {
        for (index, key) in [LCtrl, LShift, LAlt, LGui, RCtrl, RShift, RAlt, RGui]
            .into_iter()
            .enumerate()
        {
            let row = [A as u16, key as u16, 1, 1, 1];
            let expected = 0xc015 + ((index as u16) << 8);
            assert_eq!(encode(row), Some(expected));
            assert_eq!(decode(expected, [0, 0]), Some([A as u16, key as u16]));

            let row = [A as u16, 0x100 | key as u16, 1, 1, 1];
            let right = expected | 0x400;
            assert_eq!(encode(row), Some(right));
            let right_key = [RCtrl, RShift, RAlt, RGui][index % 4];
            assert_eq!(
                decode(right, [0, 1]),
                Some([A as u16, 0x100 | right_key as u16])
            );
        }
    }

    #[test]
    fn colliding_flagged_rows_need_the_registered_flags() {
        for flags in [1, 2, 4, 8, 16, 31] {
            let tap = (u16::from(flags) << 8) | A as u16;
            let hold = 0x800 | LCtrl as u16;
            let row = [tap, hold, 1, 1, 1];
            assert_eq!(encode(row), Some(0xc095));
            assert_eq!(decode(0xc095, [flags, 8]), Some([tap, hold]));
        }
        assert_eq!(decode(0xc095, [0, 0]), Some([A as u16, LCtrl as u16]));
        assert_eq!(
            encode([KeyboardVolumeDown as u16, LCtrl as u16, 1, 1, 1]),
            Some(0xc012)
        );
    }

    #[test]
    fn modifier_taps_register_without_replacing_the_multi_action() {
        let actions = [LShift as u16, RAlt as u16, 1, 1, 1];
        assert_eq!(registered(actions), Some(0xc672));
        assert_eq!(encode(actions), None);
        for row in [
            [MOVE, LCtrl as u16, 1, 1, 1],
            [A as u16, MOVE + 9, 1, 1, 1],
            [A as u16, SHIFT + 10, 1, 1, 1],
            [A as u16, LCtrl as u16, 1, 1, 0],
            [1, LCtrl as u16, 1, 1, 1],
        ] {
            assert_eq!(registered(row), None);
            assert_eq!(encode(row), None);
        }
    }

    #[test]
    fn layer_holds_restore_only_tap_flags_and_obey_inclusive_ranges() {
        assert_eq!(encode([0x804, SHIFT + 7, 1, 1, 1]), Some(0xcf96));
        assert_eq!(decode(0xcf96, [8, 0x44]), Some([0x804, SHIFT + 7]));
        assert_eq!(decode(0xc010, [0; 2]), None);
        assert_eq!(decode(0xc811, [0; 2]), Some([0, 0]));
        assert_eq!(decode(0xc812, [0; 2]), Some([0, SHIFT]));
        assert_eq!(decode(0xd012, [0; 2]), Some([0, SHIFT + 8]));
        for index in [8, 9] {
            let code = encode([A as u16, SHIFT + index, 1, 1, 1]).unwrap();
            assert_eq!(decode(code, [0; 2]), None);
        }
    }
}
