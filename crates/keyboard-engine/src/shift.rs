const AUTO_FIRST: u16 = 0xd363;
const CAPS_WORD: u16 = AUTO_FIRST + 256;
const SHIFT: u16 = 0x0800;

#[derive(Clone, Copy, Default)]
enum Auto {
    #[default]
    Idle,
    Waiting {
        position: usize,
        usage: u16,
        start: u32,
    },
    Holding {
        position: usize,
    },
}

pub struct Shift {
    auto_enabled: bool,
    auto_ms: u16,
    auto: Auto,
    tap: Option<u16>,
    gesture_pending: bool,
    seen: u16,
    taps: u16,
    holds: u16,
    bypassed: u16,
    degraded: u16,
    caps_enabled: bool,
    caps_ms: u16,
    continuation: u8,
    active: bool,
    activity: u32,
}

impl Default for Shift {
    fn default() -> Self {
        Self {
            auto_enabled: false,
            auto_ms: 175,
            auto: Auto::Idle,
            tap: None,
            gesture_pending: false,
            seen: 0,
            taps: 0,
            holds: 0,
            bypassed: 0,
            degraded: 0,
            caps_enabled: true,
            caps_ms: 5000,
            continuation: 7,
            active: false,
            activity: 0,
        }
    }
}

impl Shift {
    pub fn configure(
        &mut self,
        auto_enabled: bool,
        auto_ms: u16,
        caps_enabled: bool,
        caps_ms: u16,
        continuation: u8,
    ) {
        self.auto_enabled = auto_enabled;
        self.auto_ms = auto_ms.clamp(50, 2000);
        self.caps_enabled = caps_enabled;
        self.caps_ms = caps_ms.min(30000);
        self.continuation = continuation & 7;
        self.active &= caps_enabled;
    }

    pub(crate) fn reset(&mut self) {
        self.auto = Auto::Idle;
        self.active = false;
        self.gesture_pending = false;
        self.tap = None;
    }

    pub(crate) fn pending(&self) -> bool {
        matches!(self.auto, Auto::Waiting { .. }) || (self.active && self.caps_ms != 0)
    }

    pub(crate) fn set_gesture_pending(&mut self, pending: bool) {
        self.gesture_pending = pending;
    }

    pub(crate) fn transform(&mut self, mut code: u16, position: usize, now: u32) -> u16 {
        if code == CAPS_WORD {
            self.active = self.caps_enabled && !self.active;
            self.activity = now;
            return 0;
        }
        if let Auto::Waiting {
            position: old,
            usage,
            ..
        } = self.auto
        {
            if old == position {
                return 0;
            }
            self.resolve_tap(usage);
        }
        if (AUTO_FIRST..CAPS_WORD).contains(&code) {
            self.seen = self.seen.wrapping_add(1);
            code -= AUTO_FIRST;
            if !self.auto_enabled || self.active || !(4..=0x38).contains(&code) {
                self.degraded = self.degraded.wrapping_add(1);
            } else if self.gesture_pending {
                self.bypassed = self.bypassed.wrapping_add(1);
            } else {
                self.auto = Auto::Waiting {
                    position,
                    usage: code,
                    start: now,
                };
                return 0;
            }
        }
        self.caps_press(code, now)
    }

    pub(crate) fn macro_press(&mut self, code: u16, started: u32, now: u32) -> u16 {
        // Stock macros share a cycle timestamp. Keep newer physical activity.
        let time = if now.wrapping_sub(self.activity) < now.wrapping_sub(started) {
            self.activity
        } else {
            started
        };
        self.caps_press(code, time)
    }

    fn caps_press(&mut self, mut code: u16, now: u32) -> u16 {
        if self.active && code & 0xc000 == 0 {
            match code as u8 {
                4..=0x1d => {
                    code |= SHIFT;
                    self.activity = now;
                }
                0xe0..=0xe7 => {}
                0x1e..=0x27 if self.continuation & 1 != 0 => self.activity = now,
                0x2a if self.continuation & 4 != 0 => self.activity = now,
                0x2d | 0x38 | 0x56 => self.activity = now,
                _ => self.active = false,
            }
        }
        code
    }

    fn resolve_tap(&mut self, usage: u16) {
        self.auto = Auto::Idle;
        self.taps = self.taps.wrapping_add(1);
        self.tap = Some(usage);
    }

    pub(crate) fn take_tap(&mut self) -> Option<u16> {
        self.tap.take()
    }

    pub(crate) fn release(&mut self, position: usize, _now: u32) {
        match self.auto {
            Auto::Waiting {
                position: old,
                usage,
                ..
            } if position == old => self.resolve_tap(usage),
            Auto::Holding { position: old } if position == old => self.auto = Auto::Idle,
            _ => {}
        }
    }

    pub(crate) fn tick(&mut self, now: u32, playing: bool) -> Option<(usize, u16)> {
        if !playing
            && self.active
            && self.caps_ms != 0
            && now.wrapping_sub(self.activity) > self.caps_ms.into()
        {
            self.active = false;
        }
        if let Auto::Waiting {
            position,
            usage,
            start,
        } = self.auto
            && now.wrapping_sub(start) > self.auto_ms.into()
        {
            self.auto = Auto::Holding { position };
            self.holds = self.holds.wrapping_add(1);
            return Some((position, usage | SHIFT));
        }
        None
    }

    pub fn auto_state(&self) -> [u16; 8] {
        let state = match self.auto {
            Auto::Idle => 0,
            Auto::Waiting { .. } => 1,
            Auto::Holding { .. } => 2,
        };
        [
            self.auto_enabled.into(),
            self.auto_ms,
            state,
            self.seen,
            self.taps,
            self.holds,
            self.bypassed,
            self.degraded,
        ]
    }

    pub fn caps_state(&self) -> [u16; 4] {
        [
            self.caps_enabled.into(),
            self.active.into(),
            self.caps_ms,
            self.continuation.into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled() -> Shift {
        let mut shift = Shift::default();
        shift.configure(true, 175, true, 5000, 7);
        shift
    }

    #[test]
    fn rollover_taps_in_order_and_holds_once_across_timer_wrap() {
        let mut shift = enabled();
        assert_eq!(shift.auto_state(), [1, 175, 0, 0, 0, 0, 0, 0]);
        let start = u32::MAX - 100;
        assert_eq!(shift.transform(AUTO_FIRST + 4, 0, start), 0);
        assert!(shift.pending());
        assert_eq!(shift.auto_state()[2], 1);
        assert_eq!(shift.transform(AUTO_FIRST + 5, 1, start + 1), 0);
        assert_eq!(shift.take_tap(), Some(4));
        assert_eq!(shift.take_tap(), None);
        shift.release(0, start + 2);
        assert_eq!(shift.tick(75, false), None);
        assert_eq!(shift.tick(76, false), Some((1, SHIFT | 5)));
        assert_eq!(shift.tick(77, false), None);
        assert_eq!(shift.auto_state(), [1, 175, 2, 2, 1, 1, 0, 0]);
        shift.release(1, 80);
        assert_eq!(shift.take_tap(), None);
        assert_eq!(shift.auto_state()[2], 0);
        assert!(!shift.pending());
    }

    #[test]
    fn taps_before_interrupting_modifier_and_on_early_release() {
        let mut shift = enabled();
        assert_eq!(shift.transform(AUTO_FIRST + 0x38, 79, 100), 0);
        assert_eq!(shift.transform(0xe1, 0, 111), 0xe1);
        assert_eq!(shift.take_tap(), Some(0x38));
        shift.release(79, 120);
        assert_eq!(shift.take_tap(), None);
        assert_eq!(shift.transform(AUTO_FIRST + 4, 79, 124), 0);
        shift.release(79, 125);
        assert_eq!(shift.take_tap(), Some(4));
        assert_eq!(shift.auto_state(), [1, 175, 0, 2, 2, 0, 0, 0]);
    }

    #[test]
    fn invalid_disabled_and_unresolved_gestures_degrade_to_plain_keys() {
        let mut shift = enabled();
        assert_eq!(shift.transform(AUTO_FIRST + 0x39, 1, 10), 0x39);
        shift.set_gesture_pending(true);
        assert_eq!(shift.transform(AUTO_FIRST + 6, 2, 12), 6);
        shift.set_gesture_pending(false);
        shift.configure(false, 0, false, u16::MAX, 255);
        assert_eq!(shift.transform(AUTO_FIRST + 5, 3, 13), 5);
        assert_eq!(shift.transform(CAPS_WORD, 4, 14), 0);
        assert_eq!(shift.transform(4, 5, 15), 4);
        assert_eq!(shift.auto_state(), [0, 50, 0, 3, 0, 0, 1, 2]);
        assert_eq!(shift.caps_state(), [0, 0, 30000, 7]);
        assert!(!shift.pending());
    }

    #[test]
    fn caps_word_shifts_letters_only_and_preserves_hyphenated_words() {
        let mut shift = enabled();
        assert_eq!(shift.transform(CAPS_WORD, 0, 20), 0);
        assert_eq!(shift.caps_state(), [1, 1, 5000, 7]);
        assert_eq!(shift.transform(AUTO_FIRST + 0x1d, 1, 21), SHIFT | 0x1d);
        assert_eq!(shift.auto_state(), [1, 175, 0, 1, 0, 0, 0, 1]);
        for code in [0x1e, 0x27, 0x2a, 0x2d, 0x38, 0x56, 0xe0, 0x4401, 0xd25c] {
            assert_eq!(shift.transform(code, 2, 22), code);
            assert_eq!(shift.caps_state()[1], 1);
        }
        assert_eq!(shift.transform(0x0104, 3, 23), 0x0904);
        assert_eq!(shift.transform(0x2c, 4, 24), 0x2c);
        assert_eq!(shift.transform(4, 5, 25), 4);
        shift.configure(true, 5000, true, 0, 0);
        for end in [0x1e, 0x2a, 0x2b, 0x28, 0x37] {
            shift.transform(CAPS_WORD, 0, 30);
            assert!(!shift.pending());
            shift.tick(u32::MAX, false);
            for dash in [0x2d, 0x38, 0x56] {
                assert_eq!(shift.transform(dash, 1, 31), dash);
                assert_eq!(shift.caps_state()[1], 1);
            }
            shift.transform(end, 2, 32);
            assert_eq!(shift.caps_state()[1], 0);
        }
        assert_eq!(shift.auto_state()[1], 2000);
    }

    #[test]
    fn modifiers_and_synthetic_codes_do_not_extend_idle_timer() {
        let mut shift = enabled();
        shift.configure(true, 60, true, 20, 1);
        shift.transform(CAPS_WORD, 0, u32::MAX - 20);
        shift.transform(0x27, 1, u32::MAX - 10);
        shift.transform(0xe1, 2, 5);
        shift.transform(0x4400, 3, 9);
        shift.tick(9, false);
        assert!(shift.pending());
        shift.tick(10, false);
        assert_eq!(shift.caps_state()[1], 0);
        shift.transform(CAPS_WORD, 0, 12);
        shift.configure(true, 60, false, 20, 1);
        assert_eq!(shift.caps_state()[1], 0);
        shift.transform(AUTO_FIRST + 4, 79, 13);
        assert!(shift.pending());
        shift.reset();
        assert!(!shift.pending());
        shift.release(79, 14);
        assert_eq!(shift.take_tap(), None);
        assert_eq!(shift.auto_state(), [1, 60, 0, 1, 0, 0, 0, 0]);
    }
}
