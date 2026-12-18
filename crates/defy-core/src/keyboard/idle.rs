use super::Output;

pub(crate) const WIRED_SECONDS: u16 = 600;
pub(crate) const WIRELESS_SECONDS: u16 = 300;
pub(crate) const SLEEP_SECONDS: u16 = 60;

#[derive(PartialEq)]
enum Lights {
    On,
    ManualOff,
    Idle,
}

pub(crate) struct Idle {
    limits: [u32; 2],
    sleep_after: Option<u32>,
    last_input: u32,
    sleep_start: u32,
    wired: bool,
    sleeping: bool,
    lights: Lights,
    held: bool,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            limits: [WIRELESS_SECONDS, WIRED_SECONDS].map(milliseconds),
            sleep_after: None,
            last_input: 0,
            sleep_start: 0,
            wired: false,
            sleeping: false,
            lights: Lights::On,
            held: false,
        }
    }
}

fn milliseconds(seconds: u16) -> u32 {
    u32::from(seconds) * 1000
}

impl Idle {
    pub(crate) fn configure(&mut self, wired: u16, wireless: u16, sleep: Option<u16>) {
        self.limits = [wireless, wired].map(milliseconds);
        self.sleep_after = sleep.map(milliseconds);
    }

    pub(super) fn enabled(&self) -> bool {
        self.lights == Lights::On
    }

    fn cancel_sleep(&mut self, emit: &mut impl FnMut(Output)) {
        if core::mem::take(&mut self.sleeping) {
            emit(Output::Sleep(false));
        }
    }

    pub(super) fn reset(&mut self, now: u32, emit: &mut impl FnMut(Output)) {
        self.last_input = now;
        self.sleep_start = now;
        self.cancel_sleep(emit);
    }

    pub(super) fn enable(&mut self, emit: &mut impl FnMut(Output)) {
        if !self.enabled() {
            self.lights = Lights::On;
            self.cancel_sleep(emit);
            emit(Output::LightingEnabled(true));
        }
    }

    pub(super) fn toggle(&mut self, emit: &mut impl FnMut(Output)) {
        if self.enabled() {
            self.lights = Lights::ManualOff;
            emit(Output::LightingEnabled(false));
        } else {
            self.enable(emit);
        }
    }

    pub(super) fn scan(&mut self, now: u32, held: bool, emit: &mut impl FnMut(Output)) {
        if self.held || held {
            self.input(now, emit);
        }
        self.held = held;
    }

    fn input(&mut self, now: u32, emit: &mut impl FnMut(Output)) {
        self.reset(now, emit);
        if self.lights == Lights::Idle {
            self.enable(emit);
        }
    }

    pub(super) fn tick(&mut self, now: u32, wired: bool, emit: &mut impl FnMut(Output)) {
        if self.wired && !wired {
            self.sleep_start = now;
        }
        self.wired = wired;
        if wired || self.sleep_after.is_none() {
            self.cancel_sleep(emit);
        }
        if self.held {
            self.input(now, emit);
            return;
        }
        let limit = self.limits[usize::from(wired)];
        if self.enabled() && limit != 0 && now.wrapping_sub(self.last_input) > limit {
            self.lights = Lights::Idle;
            self.sleep_start = now;
            emit(Output::LightingEnabled(false));
        }
        if !wired
            && !self.enabled()
            && !self.sleeping
            && self
                .sleep_after
                .is_some_and(|limit| now.wrapping_sub(self.sleep_start) > limit)
        {
            self.sleeping = true;
            emit(Output::Sleep(true));
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::keyboard::Keyboard;
    use Output::{LightingEnabled, Sleep};
    use std::vec::Vec;

    fn tick(k: &mut Keyboard, now: u32, wired: bool) -> Vec<Output> {
        let mut events = Vec::new();
        k.tick_idle(now, wired, |out| events.push(out));
        k.tick(now);
        events
    }

    fn scan(k: &mut Keyboard, bits: u16) -> Vec<Output> {
        let mut events = Vec::new();
        k.scan_rows([bits, 0, 0, 0, 0], || {}, |out| events.push(out));
        events
    }

    #[test]
    fn defaults_expire_strictly_after_the_limit_across_rollover() {
        for (wired, limit) in [(true, 600_000), (false, 300_000)] {
            let mut k = Keyboard::default();
            let start = u32::MAX - 23;
            k.half_connected(start, |_| panic!());
            assert!(tick(&mut k, start.wrapping_add(limit), wired).is_empty());
            assert_eq!(
                tick(&mut k, start.wrapping_add(limit + 1), wired),
                [LightingEnabled(false)]
            );
            assert!(tick(&mut k, start.wrapping_add(limit + 90_000), wired).is_empty());
        }
    }

    #[test]
    fn holding_and_releasing_a_key_reset_the_timer_and_preserve_the_wake_key() {
        let mut k = Keyboard::default();
        k.idle.configure(1, 1, Some(0));
        scan(&mut k, 1);
        assert!(tick(&mut k, 4000, true).is_empty());
        scan(&mut k, 0);
        assert!(tick(&mut k, 5000, true).is_empty());
        assert_eq!(tick(&mut k, 5001, true), [LightingEnabled(false)]);
        assert!(tick(&mut k, 7000, true).is_empty());
        assert!(matches!(
            scan(&mut k, 1).as_slice(),
            [LightingEnabled(true), Output::Keyboard(_)]
        ));
        assert!(matches!(scan(&mut k, 0).as_slice(), [Output::Keyboard(_)]));
    }

    #[test]
    fn zero_lighting_limits_allow_manual_off_and_delayed_sleep_after_unplug() {
        let mut k = Keyboard::default();
        k.idle.configure(0, 0, Some(0));
        let mut custom = [0; 800];
        custom[..2].copy_from_slice(&[0x4302, 4]);
        k.configure_keymap(&custom, true);
        assert!(tick(&mut k, 900_000, true).is_empty());
        assert_eq!(scan(&mut k, 1), [LightingEnabled(false)]);
        scan(&mut k, 0);
        assert!(tick(&mut k, 902_000, true).is_empty());
        assert!(tick(&mut k, 903_000, false).is_empty());
        assert_eq!(tick(&mut k, 903_001, false), [Sleep(true)]);
        assert!(tick(&mut k, 904_000, false).is_empty());
        assert!(matches!(
            scan(&mut k, 2).as_slice(),
            [Sleep(false), Output::Keyboard(_)]
        ));
        scan(&mut k, 0);
        assert_eq!(scan(&mut k, 1), [LightingEnabled(true)]);
        assert!(tick(&mut k, 2_000_000, false).is_empty());
    }

    #[test]
    fn pending_effect_only_wakes_on_ordinary_input_and_uses_current_shift() {
        let mut k = Keyboard::default();
        let mut custom = [0; 800];
        custom[..2].copy_from_slice(&[0x4300, 0xe1]);
        k.configure_keymap(&custom, true);
        assert_eq!(tick(&mut k, 300_001, false), [LightingEnabled(false)]);
        assert!(scan(&mut k, 1).is_empty());
        assert!(scan(&mut k, 0).is_empty());
        assert!(matches!(
            scan(&mut k, 2).as_slice(),
            [
                LightingEnabled(true),
                Output::Effect(crate::lighting::Direction::Previous),
                Output::Keyboard(_)
            ]
        ));
    }

    #[test]
    fn full_range_and_timer_edits_preserve_elapsed_time() {
        let mut k = Keyboard::default();
        k.idle.configure(u16::MAX, u16::MAX, Some(60));
        assert!(tick(&mut k, 65_535_000, false).is_empty());
        k.idle.configure(10, 10, Some(60));
        assert_eq!(tick(&mut k, 65_535_000, false), [LightingEnabled(false)]);
        assert!(tick(&mut k, 65_595_000, false).is_empty());
        assert_eq!(tick(&mut k, 65_595_001, false), [Sleep(true)]);
        let mut events = Vec::new();
        k.half_connected(65_595_100, |out| events.push(out));
        assert_eq!(events, [Sleep(false), LightingEnabled(true)]);
        assert!(tick(&mut k, 65_605_100, false).is_empty());
    }
}
