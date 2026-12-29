//! One pass over both halves. The left half's rows are driven high one at a time and its
//! columns read; the right half is strobed in step, so its transfers give the left half's
//! lines time to settle.

use crate::{
    Bus,
    debounce::Debounce,
    expander::Expander,
    lighting,
    wiring::{self, ELECTRICAL_COLUMNS, ELECTRICAL_ROWS, HALF_ROWS, ROWS},
};

/// The left half's matrix pins.
pub trait Left {
    fn drive(&mut self, row: usize, high: bool);
    /// The seven column inputs, column 0 in bit 0.
    fn columns(&mut self) -> u8;
    /// Waits for a driven row to reach the columns when no transfer did the waiting.
    fn settle(&mut self);
}

/// The right half has one strobe more than the left half has rows.
pub const STEPS: usize = ELECTRICAL_COLUMNS;

#[derive(Default)]
pub struct Scanner {
    expander: Expander<{ crate::A7_HIGH }>,
    debounce: Debounce,
    electrical: [u8; ELECTRICAL_ROWS],
}

impl Scanner {
    pub fn status(&mut self, bus: &mut impl Bus, now: u32, layer: u8) {
        self.expander.status(bus, now, layer >> 2);
    }

    pub fn right_present(&self) -> bool {
        self.expander.up()
    }

    pub fn begin(&mut self, bus: &mut impl Bus, now_ms: u32) {
        self.electrical = [0; ELECTRICAL_ROWS];
        let was_up = self.expander.up();
        if self.expander.service(bus, now_ms) && !was_up && crate::MODEL.leds != 0 {
            lighting::shut_down(bus, lighting::RIGHT);
        }
    }

    pub fn step(&mut self, left: &mut impl Left, bus: &mut impl Bus, now_ms: u32, step: usize) {
        let row = (step < HALF_ROWS).then_some(step);
        if let Some(row) = row {
            left.drive(row, true);
        }
        let waited = self.expander.select(bus, now_ms, step);
        if let Some(row) = row {
            if !waited {
                left.settle();
            }
            self.electrical[row] = left.columns();
            left.drive(row, false);
        }
        if let Some(port) = self.expander.sense(bus, now_ms) {
            wiring::sense(step, port, &mut self.electrical);
        }
    }

    /// The debounced logical matrix after the last step.
    pub fn finish(&mut self, now_ms: u32) -> [u16; ROWS] {
        if self.expander.up() && !wiring::plausible(&self.electrical) {
            self.expander.fail(now_ms);
        }
        if !self.expander.up() {
            self.electrical[HALF_ROWS..].fill(0);
        }
        self.debounce.update(wiring::rows(&self.electrical), now_ms)
    }

    pub fn pass(&mut self, left: &mut impl Left, bus: &mut impl Bus, now_ms: u32) -> [u16; ROWS] {
        self.begin(bus, now_ms);
        for step in 0..STEPS {
            self.step(left, bus, now_ms, step);
        }
        self.finish(now_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        debounce::DEBOUNCE_MS,
        expander::{RETRY_MS, VERIFY_MS},
        mock::Wires,
        wiring::{KEYS, logical},
    };

    fn only(key: usize) -> [u16; ROWS] {
        let mut rows = [0; ROWS];
        let (row, column) = logical(key);
        rows[usize::from(row)] = 1 << column;
        rows
    }

    /// Scans every millisecond for `time` milliseconds and returns the last result.
    fn run(scanner: &mut Scanner, wires: &Wires, now: &mut u32, time: u32) -> [u16; ROWS] {
        let mut rows = [0; ROWS];
        for _ in 0..=time {
            rows = scanner.pass(&mut &*wires, &mut &*wires, *now);
            *now += 1;
        }
        rows
    }

    #[test]
    fn layer_indicators_leave_the_sense_lines_alone() {
        let mut scanner = Scanner::default();
        let wires = Wires::default();
        let mut now = 0;
        wires.pressed.set(1 << 51);
        for (layer, pins) in [(4, 0x40), (8, 0x80), (0, 0xc0)] {
            scanner.begin(&mut &wires, now);
            scanner.status(&mut &wires, now, layer);
            assert_eq!(wires.status_pins(), pins);
            assert_eq!(run(&mut scanner, &wires, &mut now, 10), only(51));
        }
    }

    #[test]
    fn every_key_on_both_halves_reaches_its_logical_position() {
        let (mut scanner, wires, mut now) = (Scanner::default(), Wires::default(), 0);
        run(&mut scanner, &wires, &mut now, 2);
        assert!(scanner.right_present());
        assert_eq!(wires.leds.get(), [None, Some(false)]);
        assert!(wires.is_set_up() && wires.status_leds_off());
        for key in 0..KEYS {
            wires.pressed.set(1 << key);
            let rows = run(&mut scanner, &wires, &mut now, DEBOUNCE_MS);
            assert_eq!(rows, only(key), "key {key}");
        }
        wires.pressed.set(0);
        assert_eq!(run(&mut scanner, &wires, &mut now, DEBOUNCE_MS), [0; ROWS]);
    }

    #[test]
    fn unplugging_releases_the_right_half_and_keeps_the_left() {
        let (mut scanner, wires, mut now) = (Scanner::default(), Wires::default(), 0);
        wires.pressed.set(1 << 3 | 1 << (KEYS / 2) | 1 << 51);
        let held = run(&mut scanner, &wires, &mut now, 10);
        assert_eq!(held.iter().map(|row| row.count_ones()).sum::<u32>(), 3);

        wires.unplugged.set(true);
        assert_eq!(run(&mut scanner, &wires, &mut now, DEBOUNCE_MS), only(3));
        assert!(!scanner.right_present());

        let (sent, settled) = (wires.transfers.get(), wires.settles.get());
        assert_eq!(run(&mut scanner, &wires, &mut now, RETRY_MS * 3), only(3));
        let attempts = wires.transfers.get() - sent;
        assert!((3..=4).contains(&attempts), "{attempts} attempts");
        assert!(wires.settles.get() - settled >= RETRY_MS * 3 * HALF_ROWS as u32);

        wires.plug_in();
        let rows = run(&mut scanner, &wires, &mut now, RETRY_MS + DEBOUNCE_MS);
        assert_eq!(rows, held);
        assert_eq!(wires.leds.get()[1], Some(false));
        assert!(wires.status_leds_off());
    }

    #[test]
    fn a_cable_pulled_during_a_pass_drops_the_right_half() {
        let (mut scanner, wires, mut now) = (Scanner::default(), Wires::default(), 0);
        wires.pressed.set(1 << 40 | 1 << 7);
        let held = run(&mut scanner, &wires, &mut now, 10);
        for fail_after in 0..14 {
            wires.fail_after.set(Some(fail_after));
            scanner.pass(&mut &wires, &mut &wires, now);
            assert!(wires.unplugged.get() && !scanner.right_present());
            let rows = run(&mut scanner, &wires, &mut now, DEBOUNCE_MS);
            assert_eq!(rows, only(7), "transfer {fail_after}");
            wires.plug_in();
            let rows = run(&mut scanner, &wires, &mut now, RETRY_MS + DEBOUNCE_MS);
            assert_eq!(rows, held, "transfer {fail_after}");
        }
    }

    #[test]
    fn an_expander_that_lost_its_setup_is_set_up_again() {
        let (mut scanner, wires, mut now) = (Scanner::default(), Wires::default(), 0);
        wires.pressed.set(1 << 2);
        run(&mut scanner, &wires, &mut now, 10);
        wires.plug_in();
        scanner.pass(&mut &wires, &mut &wires, now);
        assert!(!scanner.right_present(), "floating sense lines are no keys");
        let rows = run(&mut scanner, &wires, &mut now, RETRY_MS + DEBOUNCE_MS);
        assert_eq!(rows, only(2));
        assert!(scanner.right_present() && wires.is_set_up());

        wires.corrupt_direction();
        let rows = run(
            &mut scanner,
            &wires,
            &mut now,
            VERIFY_MS + RETRY_MS + DEBOUNCE_MS,
        );
        assert_eq!(rows, only(2));
        assert!(scanner.right_present() && wires.is_set_up());
    }
}
