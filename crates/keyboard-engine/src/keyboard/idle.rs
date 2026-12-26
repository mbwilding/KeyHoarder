use super::{Output, ROWS};
use crate::geometry::COLUMNS;

pub const WIRED_SECONDS: u16 = 0;
pub const WIRELESS_SECONDS: u16 = 300;
pub const SLEEP_ENABLED: bool = true;
pub const SLEEP_SECONDS: u16 = 300;

#[derive(PartialEq)]
enum Lights {
    On,
    ManualOff,
    Idle,
}

pub struct Idle {
    limits: [u32; 2],
    sleep_after: Option<u32>,
    last_input: u32,
    sleep_start: u32,
    wired: bool,
    sleeping: bool,
    lights: Lights,
    positions: [u16; ROWS],
    held: bool,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            limits: [WIRELESS_SECONDS, WIRED_SECONDS].map(milliseconds),
            sleep_after: (keyboards::BOARD.features.battery && SLEEP_ENABLED)
                .then(|| milliseconds(SLEEP_SECONDS)),
            last_input: 0,
            sleep_start: 0,
            wired: false,
            sleeping: false,
            lights: Lights::On,
            positions: [0; ROWS],
            held: false,
        }
    }
}

fn milliseconds(seconds: u16) -> u32 {
    u32::from(seconds) * 1000
}

impl Idle {
    pub fn configure(&mut self, wired: u16, wireless: u16, sleep: Option<u16>) {
        self.limits = [wireless, wired].map(milliseconds);
        self.sleep_after = sleep.map(milliseconds);
    }

    pub fn sleeping(&self) -> bool {
        self.sleeping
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

    pub(super) fn press(&mut self, position: usize) {
        self.positions[position / COLUMNS] |= 1 << (position % COLUMNS);
    }

    pub(super) fn scan(
        &mut self,
        now: u32,
        rows: &[u16; ROWS],
        chord: bool,
        emit: &mut impl FnMut(Output),
    ) {
        let mut held = chord;
        let mut activity = self.held;
        for (active, down) in self.positions.iter_mut().zip(rows) {
            activity |= *active != 0;
            *active &= down;
            held |= *active != 0;
        }
        if activity || chord {
            self.input(now, emit);
        }
        self.held = held;
    }

    pub(super) fn input(&mut self, now: u32, emit: &mut impl FnMut(Output)) {
        self.reset(now, emit);
        if self.lights == Lights::Idle {
            self.enable(emit);
        }
    }

    pub(super) fn tick(&mut self, now: u32, wired: bool, emit: &mut impl FnMut(Output)) {
        if self.wired && !wired {
            self.last_input = now;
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
        k.scan_rows(
            crate::keyboard::first_row(bits),
            || {},
            |out| events.push(out),
        );
        events
    }

    #[test]
    fn idle_timers_expire_strictly_after_the_limit_across_rollover() {
        for (wired, limit) in [(true, 600_000), (false, 300_000)] {
            let mut k = Keyboard::default();
            if wired {
                assert!(tick(&mut k, limit + 1, true).is_empty());
                k.idle.configure(600, WIRELESS_SECONDS, None);
            }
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
        k.configure_keymap(&[4; crate::geometry::KEYS]);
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
    fn unplugging_restarts_the_wireless_timeout() {
        for start in [0, u32::MAX - 400_000] {
            let mut k = Keyboard::default();
            tick(&mut k, start, true);
            scan(&mut k, 1);
            scan(&mut k, 0);
            let unplugged = start.wrapping_add(390_000);
            assert!(tick(&mut k, unplugged.wrapping_sub(1), true).is_empty());
            assert!(tick(&mut k, unplugged, false).is_empty());
            let limit = u32::from(WIRELESS_SECONDS) * 1000;
            assert!(tick(&mut k, unplugged.wrapping_add(limit), false).is_empty());
            assert_eq!(
                tick(&mut k, unplugged.wrapping_add(limit + 1), false),
                [LightingEnabled(false)]
            );
        }
    }

    #[test]
    fn zero_lighting_limits_allow_manual_off_and_delayed_sleep_after_unplug() {
        let mut k = Keyboard::default();
        k.idle.configure(0, 0, Some(0));
        let mut custom = [0; crate::geometry::KEYS];
        custom[..2].copy_from_slice(&[0x4302, 4]);
        k.configure_keymap(&custom);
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
        let mut custom = [0; crate::geometry::KEYS];
        custom[..2].copy_from_slice(&[0x4300, 0xe1]);
        k.configure_keymap(&custom);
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

    fn blanked(keys: &[u16]) -> Keyboard {
        let mut k = Keyboard::default();
        let mut custom = [0; crate::geometry::KEYS];
        custom[..keys.len()].copy_from_slice(keys);
        k.configure_keymap(&custom);
        k.idle.configure(1, 1, Some(1));
        assert_eq!(tick(&mut k, 1001, true), [LightingEnabled(false)]);
        k
    }

    fn cycle(k: &mut Keyboard, now: u32, bits: u16) -> Vec<Output> {
        let mut events = tick(k, now, true);
        events.extend(scan(k, bits));
        events
    }

    fn play(k: &mut Keyboard, program: &[u8]) {
        let mut bytes = [0; 2048];
        bytes[..program.len()].copy_from_slice(program);
        k.playback.replace(&bytes);
        k.playback.start(0, k.now);
    }

    #[test]
    fn explicit_macro_edges_wake_even_without_a_report() {
        let mut k = blanked(&[]);
        play(&mut k, &[9, 6, 4, 2, 3, 233, 7, 4, 11, 0]);
        assert!(k.tick(1002));
        assert_eq!(scan(&mut k, 0), [LightingEnabled(true)]);
        assert!(cycle(&mut k, 1003, 0).is_empty());
        assert!(cycle(&mut k, 2002, 0).is_empty());
        assert_eq!(cycle(&mut k, 2003, 0), [LightingEnabled(false)]);
        assert!(k.tick(2004));
        assert_eq!(scan(&mut k, 0), [LightingEnabled(true)]);
        assert!(cycle(&mut k, 3004, 0).is_empty());
        assert_eq!(cycle(&mut k, 3005, 0), [LightingEnabled(false)]);
    }

    #[test]
    fn physical_trigger_counts_but_macro_holds_and_waits_do_not_refresh_idle() {
        let mut k = blanked(&[53852]);
        let mut bytes = [0; 2048];
        bytes[..8].copy_from_slice(&[6, 4, 2, 7, 208, 7, 4, 0]);
        k.playback.replace(&bytes);
        assert_eq!(scan(&mut k, 1), [LightingEnabled(true)]);
        assert!(matches!(
            cycle(&mut k, 1002, 1).as_slice(),
            [Output::Keyboard(_)]
        ));
        assert!(cycle(&mut k, 1003, 0).is_empty());
        assert_eq!(cycle(&mut k, 2004, 0), [LightingEnabled(false)]);
        assert!(matches!(
            cycle(&mut k, 3003, 0).as_slice(),
            [LightingEnabled(true), Output::Keyboard(_)]
        ));
    }

    #[test]
    fn macro_sentinels_and_consumed_controls_follow_their_own_hooks() {
        let mut k = blanked(&[]);
        play(&mut k, &[11, 2, 0, 5, 13, 0, 0]);
        assert!(cycle(&mut k, 1002, 0).is_empty());
        assert!(cycle(&mut k, 1003, 0).is_empty());
        assert_eq!(cycle(&mut k, 1008, 0), [LightingEnabled(true)]);
        let mut k = blanked(&[]);
        play(&mut k, &[5, 0x43, 0, 5, 0x43, 2, 0]);
        assert!(cycle(&mut k, 1002, 0).is_empty());
        assert!(cycle(&mut k, 1003, 0).is_empty());
        assert_eq!(
            cycle(&mut k, 1004, 0),
            [
                LightingEnabled(true),
                Output::Effect(crate::lighting::Direction::Next)
            ]
        );
    }

    #[test]
    fn delayed_keys_wake_at_the_decision_and_keep_resolved_holds_active() {
        for (code, limit) in [(0xc015, 199), (0xd367, 175), (53980, 199)] {
            let mut k = blanked(&[code]);
            k.shift.configure(
                crate::shift::AutoShift {
                    enabled: true,
                    ..Default::default()
                },
                Default::default(),
            );
            let mut bindings = [u16::MAX; 774];
            bindings[..6].copy_from_slice(&[4, 5, 6, 7, 8, 1]);
            k.entries.set_map(&bindings);
            assert!(scan(&mut k, 1).is_empty());
            assert!(cycle(&mut k, 1001 + limit, 1).is_empty());
            let event = cycle(&mut k, 1002 + limit, 1);
            assert_eq!(event.first(), Some(&LightingEnabled(true)), "{code}");
            assert!(tick(&mut k, 4000, true).is_empty());
            scan(&mut k, 0);
            assert_eq!(tick(&mut k, 5001, true), [LightingEnabled(false)]);
        }
    }

    #[test]
    fn delayed_taps_and_consumed_triggers_are_distinct_from_an_unbound_key() {
        for code in [0xc015, 0xd367] {
            let mut k = blanked(&[code]);
            k.shift.configure(
                crate::shift::AutoShift {
                    enabled: true,
                    ..Default::default()
                },
                Default::default(),
            );
            assert!(scan(&mut k, 1).is_empty());
            let events = cycle(&mut k, 1020, 0);
            assert_eq!(
                events
                    .iter()
                    .filter(|out| **out == LightingEnabled(true))
                    .count(),
                1
            );
        }
        let mut k = blanked(&[53980]);
        let mut bindings = [u16::MAX; 774];
        bindings[..6].copy_from_slice(&[4, 5, 6, 7, 8, 1]);
        k.entries.set_map(&bindings);
        assert!(scan(&mut k, 1).is_empty());
        assert!(cycle(&mut k, 1017, 1).is_empty());
        assert!(cycle(&mut k, 1020, 0).is_empty());
        assert!(cycle(&mut k, 1270, 0).is_empty());
        assert!(matches!(
            cycle(&mut k, 1271, 0).as_slice(),
            [
                LightingEnabled(true),
                Output::Keyboard(_),
                Output::Keyboard(_)
            ]
        ));
        let mut k = blanked(&[0xd463, 0]);
        assert!(scan(&mut k, 1).is_empty());
        assert_eq!(scan(&mut k, 2), [LightingEnabled(true)]);
    }

    #[test]
    fn chord_activity_tracks_the_action_and_the_final_member_release() {
        let mut k = blanked(&[4, 5]);
        let mut chords = [0; 289];
        chords[..10].copy_from_slice(&[1, 0, 1, 255, 255, 255, 255, 0, 1, 6]);
        k.chords.configure(&chords, 10, 0);
        assert!(scan(&mut k, 1).is_empty());
        assert!(cycle(&mut k, 1011, 1).is_empty());
        assert!(matches!(
            cycle(&mut k, 1012, 3).as_slice(),
            [LightingEnabled(true), Output::Keyboard(_)]
        ));
        assert!(tick(&mut k, 3012, true).is_empty());
        assert!(matches!(scan(&mut k, 2).as_slice(), [Output::Keyboard(_)]));
        assert_eq!(cycle(&mut k, 4013, 2), [LightingEnabled(false)]);
        assert_eq!(cycle(&mut k, 4014, 0), [LightingEnabled(true)]);
        assert_eq!(cycle(&mut k, 5015, 1), [LightingEnabled(false)]);
        assert!(cycle(&mut k, 5025, 1).is_empty());
        assert!(matches!(
            cycle(&mut k, 5026, 1).as_slice(),
            [LightingEnabled(true), Output::Keyboard(_)]
        ));
    }
}
