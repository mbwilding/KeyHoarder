//! One timer for the whole matrix: a scan is passed on once it has stayed the same for
//! `DEBOUNCE_MS`, presses and releases alike.

use crate::wiring::ROWS;

pub const DEBOUNCE_MS: u32 = 5;

#[derive(Default)]
pub struct Debounce {
    raw: [u16; ROWS],
    settled: [u16; ROWS],
    changed: u32,
    pending: bool,
}

impl Debounce {
    pub fn update(&mut self, raw: [u16; ROWS], now_ms: u32) -> [u16; ROWS] {
        if raw != self.raw {
            self.raw = raw;
            self.changed = now_ms;
            self.pending = true;
        } else if self.pending && now_ms.wrapping_sub(self.changed) >= DEBOUNCE_MS {
            self.settled = raw;
            self.pending = false;
        }
        self.settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: [u16; ROWS] = [0; ROWS];
    const DOWN: [u16; ROWS] = [1, 0, 0, 0, 0x80];

    #[test]
    fn a_change_is_passed_on_after_it_holds_for_the_debounce_time() {
        let mut debounce = Debounce::default();
        assert_eq!(debounce.update(DOWN, 10), UP);
        assert_eq!(debounce.update(DOWN, 14), UP);
        assert_eq!(debounce.update(DOWN, 15), DOWN);
        assert_eq!(debounce.update(UP, 16), DOWN);
        assert_eq!(debounce.update(UP, 20), DOWN);
        assert_eq!(debounce.update(UP, 21), UP);
    }

    #[test]
    fn bounce_restarts_the_timer() {
        let mut debounce = Debounce::default();
        debounce.update(DOWN, 0);
        debounce.update(UP, 3);
        debounce.update(DOWN, 4);
        assert_eq!(debounce.update(DOWN, 8), UP);
        assert_eq!(debounce.update(DOWN, 9), DOWN);
    }

    #[test]
    fn the_timer_survives_the_clock_wrapping() {
        let mut debounce = Debounce::default();
        debounce.update(DOWN, u32::MAX - 1);
        assert_eq!(debounce.update(DOWN, 2), UP);
        assert_eq!(debounce.update(DOWN, 3), DOWN);
    }
}
