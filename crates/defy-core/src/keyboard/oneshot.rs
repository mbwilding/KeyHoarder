use super::{Keymap, Output};
use crate::layout::LayerAction;

const FIRST: u16 = 0xc001;
const HOLD: u16 = 250;
const TIMEOUT: u16 = 2500;

#[derive(Default)]
pub(super) struct OneShot {
    active: u16,
    pressed: u16,
    sticky: u16,
    previous: u16,
    started: u16,
    cancel: bool,
    rescan: bool,
    fresh: u8,
    during_macro: u8,
}

fn layer(bit: u16) -> LayerAction {
    LayerAction::Shift(bit.trailing_zeros() as u8 - 8)
}

impl OneShot {
    pub(super) fn armed(&self) -> bool {
        self.active != 0
    }

    pub(super) fn needs_finish(&self) -> bool {
        self.armed() || self.rescan || self.fresh != 0
    }

    pub(super) fn modifiers(&self) -> u8 {
        self.active as u8
    }

    pub(super) fn pending(&self, now: u32, playing: bool) -> bool {
        self.rescan || (!playing && self.released() != 0 && self.age(now) > TIMEOUT)
    }

    fn age(&self, now: u32) -> u16 {
        (now as u16).wrapping_sub(self.started)
    }

    fn released(&self) -> u16 {
        self.active & !(self.pressed | self.sticky)
    }

    pub(super) fn press(
        &mut self,
        code: u16,
        now: u32,
        map: &mut Keymap,
        emit: &mut impl FnMut(Output),
    ) {
        let bit = 1u16 << (code - FIRST);
        if self.sticky & bit != 0 {
            self.sticky &= !bit;
            self.remove(bit, map, emit);
            self.cancel = false;
        } else {
            self.pressed |= bit;
            if self.previous == code && self.active & bit != 0 && self.age(now) <= TIMEOUT {
                self.sticky |= bit;
            } else {
                self.started = now as u16;
                if bit >= 256 && self.active & bit == 0 {
                    map.press_layer(layer(bit), emit);
                }
                self.active |= bit;
                self.fresh |= bit as u8;
            }
        }
        self.previous = code;
    }

    pub(super) fn release(
        &mut self,
        code: u16,
        now: u32,
        map: &mut Keymap,
        emit: &mut impl FnMut(Output),
    ) {
        let bit = 1u16 << (code - FIRST);
        if self.sticky & bit == 0 {
            self.pressed &= !bit;
            if self.age(now) > HOLD {
                self.remove(bit, map, emit);
                self.cancel = false;
            }
        }
    }

    pub(super) fn ordinary(&mut self, code: u16) {
        if matches!(code, 0 | 0xc001..=0xc010 | 54112..=54114)
            || crate::macros::macro_id(code).is_some()
            || super::led_control(code)
            || code >> 8 == 0x50
        {
            return;
        }
        self.previous = code;
        if !matches!(code, 0xe0..=0xe7 | 0x4400..=0x44ff) {
            self.cancel = true;
        }
    }

    pub(super) fn macro_start(&mut self) {
        self.during_macro = self.fresh;
    }

    pub(super) fn macro_modifiers(&self) -> u8 {
        self.during_macro & self.modifiers()
    }

    pub(super) fn macro_end(&mut self) {
        if self.pressed == 0 && self.active != 0 {
            self.cancel = true;
        }
    }

    pub(super) fn finish(
        &mut self,
        now: u32,
        playing: bool,
        map: &mut Keymap,
        emit: &mut impl FnMut(Output),
    ) {
        self.fresh = 0;
        self.rescan = false;
        if self.cancel || (!playing && self.age(now) > TIMEOUT) {
            let bits = self.released();
            if bits != 0 {
                self.remove(bits, map, emit);
                self.rescan = bits as u8 != 0;
                self.cancel = false;
            }
        }
    }

    pub(super) fn consume_tap(
        &mut self,
        code: u16,
        map: &mut Keymap,
        emit: &mut impl FnMut(Output),
    ) {
        self.previous = code;
        self.remove(self.released(), map, emit);
    }

    pub(super) fn reset(&mut self, map: &mut Keymap, emit: &mut impl FnMut(Output)) {
        self.remove(self.active, map, emit);
        *self = Self::default();
    }

    fn remove(&mut self, bits: u16, map: &mut Keymap, emit: &mut impl FnMut(Output)) {
        let mut layers = self.active & bits & 0xff00;
        self.active &= !bits;
        while layers != 0 {
            map.release_layer(layer(layers), emit);
            layers &= layers - 1;
        }
    }
}
