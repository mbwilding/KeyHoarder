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

pub struct PerKey<const ROWS: usize, const MS: u32> {
    pub sample: [u8; ROWS],
    pub stable: [u8; ROWS],
    changed: [[u32; 8]; ROWS],
}

impl<const ROWS: usize, const MS: u32> Default for PerKey<ROWS, MS> {
    fn default() -> Self {
        Self {
            sample: [0; ROWS],
            stable: [0; ROWS],
            changed: [[0; 8]; ROWS],
        }
    }
}
impl<const ROWS: usize, const MS: u32> PerKey<ROWS, MS> {
    pub fn settles_in_ms(&self, now: u32) -> Option<u32> {
        let mut next = None;
        for row in 0..ROWS {
            let mut pending = self.sample[row] ^ self.stable[row];
            while pending != 0 {
                let bit = pending.trailing_zeros() as usize;
                let remaining = MS.saturating_sub(now.wrapping_sub(self.changed[row][bit]));
                next = Some(remaining.min(next.unwrap_or(remaining)));
                pending &= pending - 1;
            }
        }
        next
    }

    pub fn scan(&mut self, now: u32, rows: [u8; ROWS]) {
        for (row, raw) in rows.into_iter().enumerate() {
            if raw == self.sample[row] && raw == self.stable[row] {
                continue;
            }
            for bit in 0..8 {
                let mask = 1 << bit;
                if (raw ^ self.sample[row]) & mask != 0 {
                    self.changed[row][bit] = now;
                } else if now.wrapping_sub(self.changed[row][bit]) >= MS {
                    self.stable[row] = (self.stable[row] & !mask) | (raw & mask);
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
