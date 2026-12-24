#[derive(Default)]
pub struct Whole<T, const MS: u32> {
    raw: T,
    settled: T,
    changed: u32,
    pending: bool,
}

impl<T: Copy + PartialEq, const MS: u32> Whole<T, MS> {
    pub fn update(&mut self, raw: T, now_ms: u32) -> T {
        if raw != self.raw {
            self.raw = raw;
            self.changed = now_ms;
            self.pending = true;
        } else if self.pending && now_ms.wrapping_sub(self.changed) >= MS {
            self.settled = raw;
            self.pending = false;
        }
        self.settled
    }
}

pub struct PerKey<const ROWS: usize, const MS: u8> {
    pub sample: [u8; ROWS],
    pub stable: [u8; ROWS],
    changed: [[u32; 8]; ROWS],
    window: [[u8; 8]; ROWS],
}

impl<const ROWS: usize, const MS: u8> Default for PerKey<ROWS, MS> {
    fn default() -> Self {
        Self {
            sample: [0; ROWS],
            stable: [0; ROWS],
            changed: [[0; 8]; ROWS],
            window: [[0; 8]; ROWS],
        }
    }
}

impl<const ROWS: usize, const MS: u8> PerKey<ROWS, MS> {
    fn remaining(&self, now: u32, row: usize, bit: usize) -> u32 {
        u32::from(self.window[row][bit]).saturating_sub(now.wrapping_sub(self.changed[row][bit]))
    }

    /// A held switch may briefly close again during a release.
    pub fn held_unsettled(&self, now: u32) -> bool {
        for row in 0..ROWS {
            let mut held = self.stable[row];
            if held & !self.sample[row] != 0 {
                return true;
            }
            while held != 0 {
                if self.remaining(now, row, held.trailing_zeros() as usize) != 0 {
                    return true;
                }
                held &= held - 1;
            }
        }
        false
    }

    pub fn settles_in_ms(&self, now: u32) -> Option<u32> {
        let mut next = None;
        for row in 0..ROWS {
            let mut pending = self.sample[row] ^ self.stable[row];
            while pending != 0 {
                let bit = pending.trailing_zeros() as usize;
                let remaining = self.remaining(now, row, bit);
                next = Some(remaining.min(next.unwrap_or(remaining)));
                pending &= pending - 1;
            }
        }
        next
    }

    pub fn scan(&mut self, now: u32, rows: [u8; ROWS]) {
        self.scan_with(now, rows, MS);
    }

    /// Use the full window for a contact that changes again within MS.
    pub fn scan_with(&mut self, now: u32, rows: [u8; ROWS], clean_ms: u8) {
        for (row, raw) in rows.into_iter().enumerate() {
            let changed = raw ^ self.sample[row];
            let mut active = changed | (raw ^ self.stable[row]);
            while active != 0 {
                let bit = active.trailing_zeros() as usize;
                active &= active - 1;
                let mask = 1 << bit;
                if changed & mask != 0 {
                    let last = &mut self.changed[row][bit];
                    self.window[row][bit] = if now.wrapping_sub(*last) < u32::from(MS) {
                        MS
                    } else {
                        clean_ms.min(MS)
                    };
                    *last = now;
                } else if self.remaining(now, row, bit) == 0 {
                    self.stable[row] ^= mask;
                }
            }
            self.sample[row] = raw;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_contact_must_settle_after_reclosing_across_clock_wrap() {
        let mut keys = PerKey::<2, 5>::default();
        keys.scan(u32::MAX - 12, [1, 128]);
        assert!(!keys.held_unsettled(u32::MAX - 12));
        keys.scan(u32::MAX - 7, [1, 128]);
        keys.scan(u32::MAX - 2, [1, 0]);
        assert!(keys.held_unsettled(u32::MAX - 2));
        keys.scan(u32::MAX, [1, 128]);
        assert_eq!(keys.stable, keys.sample);
        assert!(keys.held_unsettled(3));
        assert!(!keys.held_unsettled(4));
    }

    #[test]
    fn a_transport_change_keeps_the_original_deadline() {
        let mut keys = PerKey::<1, 5>::default();
        keys.scan_with(100, [1], 4);
        keys.scan_with(101, [3], 3);
        assert_eq!(keys.settles_in_ms(101), Some(3));
        keys.scan_with(103, [3], 3);
        assert_eq!(keys.stable, [0]);
        keys.scan_with(104, [3], 4);
        assert_eq!(keys.stable, [3]);
    }

    #[test]
    fn a_pulse_must_survive_the_sample_at_its_deadline() {
        for clean_ms in 3..=5 {
            for duration in 1..=6 {
                let mut keys = PerKey::<1, 5>::default();
                let mut pressed = false;
                for tick in 0..=12 {
                    keys.scan_with(100 + tick, [u8::from(tick < duration)], clean_ms);
                    pressed |= keys.stable == [1];
                }
                assert_eq!(pressed, duration > u32::from(clean_ms));
                assert_eq!(keys.stable, [0]);
            }
        }
    }

    #[test]
    fn chatter_extends_only_its_own_deadline_on_both_edges() {
        for start in [100u32, u32::MAX - 3] {
            let mut keys = PerKey::<1, 5>::default();
            for (offset, raw, stable, remaining) in [
                (0, 1, 0, Some(3)),
                (1, 0, 0, None),
                (2, 3, 0, Some(3)),
                (4, 3, 0, Some(1)),
                (5, 3, 2, Some(2)),
                (7, 3, 3, None),
                (12, 2, 3, Some(3)),
                (13, 3, 3, None),
                (14, 0, 3, Some(3)),
                (17, 0, 1, Some(2)),
                (19, 0, 0, None),
            ] {
                let now = start.wrapping_add(offset);
                keys.scan_with(now, [raw], 3);
                assert_eq!(keys.stable, [stable]);
                assert_eq!(keys.settles_in_ms(now), remaining);
            }
        }
    }

    #[test]
    fn next_deadline_tracks_independent_switches_across_wrap() {
        let mut keys = PerKey::<2, 5>::default();
        assert_eq!(keys.settles_in_ms(0), None);
        keys.scan(u32::MAX - 3, [1, 0]);
        keys.scan(u32::MAX - 2, [3, 128]);
        assert_eq!(keys.settles_in_ms(0), Some(1));
        keys.scan(0, [2, 128]);
        assert_eq!(keys.settles_in_ms(0), Some(2));
        assert_eq!(keys.settles_in_ms(3), Some(0));
        keys.scan(3, [2, 128]);
        assert_eq!(keys.settles_in_ms(3), None);
    }

    #[test]
    fn a_bouncing_neighbour_only_delays_whole_matrix_debounce() {
        let mut keys = PerKey::<1, 5>::default();
        let mut matrix = Whole::<[u8; 1], 5>::default();
        for (now, raw) in [(u32::MAX - 3, 1), (0, 3), (1, 1)] {
            keys.scan(now, [raw]);
            assert_eq!(matrix.update([raw], now), [0]);
        }
        assert_eq!(keys.stable, [1]);
        assert_eq!(matrix.update([1], 6), [1]);
    }
}
