use crate::half_lighting::Update;
use keyboard_engine::{delivery as display, lighting::Lighting};

const PALETTE: u32 = 0b111;
const KEYS: u32 = 0x3ff << 3;
const GLOW: u32 = 0x3ff << 13;
const BRIGHTNESS: u32 = 1 << 23;
const MODE: u32 = 1 << 24;
const SLEEP: u32 = 1 << 25;
const BLUETOOTH: u32 = 1 << 26;
const ALL: u32 = PALETTE | KEYS | GLOW | BRIGHTNESS | MODE;

#[derive(Default)]
pub struct Delivery {
    pending: u32,
    refresh_bluetooth: bool,
    retry: bool,
}

impl Delivery {
    pub fn start(&mut self) {
        self.pending = ALL;
        self.refresh_bluetooth = true;
        self.retry = false;
    }

    pub fn retry(&mut self) {
        if !self.retry {
            self.pending |= ALL;
            self.refresh_bluetooth = true;
            self.retry = true;
        }
    }

    pub fn mark(&mut self, changes: u8) {
        if changes & display::PALETTE != 0 {
            self.pending |= PALETTE;
        }
        if changes & display::COLORS != 0 {
            self.pending |= KEYS | GLOW;
        }
        if changes & display::BRIGHTNESS != 0 {
            self.brightness();
        }
        if changes & (display::MODE | display::LAYER_INDICATORS) != 0 {
            self.mode();
        }
        if changes & display::INDICATORS != 0 {
            self.pending |= BLUETOOTH;
        }
    }

    pub fn set_sleep(&mut self, requested: bool) {
        if requested {
            self.pending |= SLEEP;
        } else {
            self.pending &= !SLEEP;
        }
    }

    pub fn brightness(&mut self) {
        self.pending |= BRIGHTNESS;
    }

    pub fn mode(&mut self) {
        self.pending |= MODE;
    }

    pub fn available(&self, allow_mode: bool) -> u32 {
        if !keyboard_engine::geometry::LIGHTING {
            self.pending & (BRIGHTNESS | SLEEP)
        } else if allow_mode {
            self.pending
        } else {
            self.pending & !MODE
        }
    }

    pub fn next_lighting(&mut self, online: bool, state: &Lighting) -> Option<(Update, bool)> {
        if core::mem::take(&mut self.refresh_bluetooth)
            && state.mode != 0
            && state.indicators.is_some()
        {
            self.pending |= BLUETOOTH;
        }
        self.next(online && state.mode_available())
    }

    pub fn next(&self, allow_mode: bool) -> Option<(Update, bool)> {
        self.select(self.available(allow_mode))
    }

    #[cfg(any(test, feature = "rf-replay"))]
    pub fn next_status(&self) -> Option<(Update, bool)> {
        self.select(self.available(true) & (BRIGHTNESS | MODE | SLEEP))
    }

    fn select(&self, pending: u32) -> Option<(Update, bool)> {
        let first = if self.retry && pending & KEYS != 0 {
            pending & KEYS
        } else {
            pending
        };
        let update = match first.trailing_zeros() as u8 {
            i @ 0..=2 => Update::Palette(i),
            i @ 3..=12 => Update::Keys(i - 3),
            i @ 13..=22 => Update::Underglow(i - 13),
            23 => Update::Brightness,
            24 => Update::Mode,
            25 => Update::Sleep,
            26 => Update::Bluetooth,
            _ => return None,
        };
        Some((update, pending & (pending - 1) != 0))
    }

    pub fn sent(&mut self, update: Update) {
        let bit = match update {
            Update::Palette(i) => i,
            Update::Keys(i) => 3 + i,
            Update::Underglow(i) => 13 + i,
            Update::Brightness => 23,
            Update::Mode => 24,
            Update::Sleep => 25,
            Update::Bluetooth => 26,
        };
        self.pending &= !(1 << bit);
        if self.pending & !(MODE | SLEEP) == 0 {
            self.retry = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_delivers_power_and_mode_without_consuming_layer_data() {
        let mut queue = Delivery::default();
        queue.start();
        queue.set_sleep(true);
        if !keyboard_engine::geometry::LIGHTING {
            assert_eq!(queue.next_status(), Some((Update::Brightness, true)));
            queue.sent(Update::Brightness);
            assert_eq!(queue.next_status(), Some((Update::Sleep, false)));
            queue.sent(Update::Sleep);
            assert_eq!(queue.next(true), None);
            return;
        }
        for (expected, more) in [
            (Update::Brightness, true),
            (Update::Mode, true),
            (Update::Sleep, false),
        ] {
            assert_eq!(queue.next_status(), Some((expected, more)));
            queue.sent(expected);
        }
        assert_eq!(queue.next_status(), None);
        queue.mode();
        assert_eq!(queue.next(true), Some((Update::Palette(0), true)));
        assert_eq!(queue.available(true), ALL & !BRIGHTNESS);
    }

    #[test]
    fn indicators_travel_with_layer_mode_or_as_a_separate_packet() {
        for (mode, expected) in [(0, Update::Mode), (1, Update::Bluetooth)] {
            let mut queue = Delivery::default();
            let mut display = display::Display::default();
            display.set_mode(mode, Default::default());
            display.dirty = 0;
            display.set_indicators(keyboard_engine::lighting::Indicators::new(1));
            queue.mark(display.dirty);
            display.set_mode(1 - mode, Default::default());
            assert_eq!(
                queue.next_lighting(true, &display.state),
                Some((expected, false))
            );
            queue.sent(expected);
            assert_eq!(queue.next(true), None);
        }
    }
}
