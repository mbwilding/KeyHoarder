use crate::geometry::{COLUMNS, POSITIONS, ROWS};

pub const DEFAULT_WINDOW_MS: u16 = 100;
pub const EMPTY_ROW: [u16; 9] = [255, 255, 255, 255, 255, 255, 0, 0, 0];

type Rows = [u16; ROWS];
type State = (Rows, Option<u16>);

#[derive(Default)]
struct Flight {
    previous: Rows,
    owned: Rows,
    owned_release: bool,
    members: Rows,
    candidates: u32,
    exact: Option<u16>,
    count: u8,
    layer: u8,
    since: u32,
    last_press: Option<u32>,
    active: Option<u16>,
    deferred: Option<State>,
    released: Option<Rows>,
}

pub struct Chords {
    membership: [u32; POSITIONS],
    sizes: [u8; 32],
    layers: [u8; 32],
    actions: [u16; 32],
    count: u8,
    window: u16,
    idle: u16,
    flight: Flight,
}

impl Default for Chords {
    fn default() -> Self {
        Self {
            membership: [0; POSITIONS],
            sizes: [0; 32],
            layers: [0; 32],
            actions: [0; 32],
            count: 0,
            window: DEFAULT_WINDOW_MS,
            idle: 100,
            flight: Flight::default(),
        }
    }
}

fn invalid_action(action: u16) -> bool {
    matches!(action, 0 | 54115..=54370)
}

pub fn upload(map: &mut [u16; 289], count: u16, fields: &[u16]) {
    map[0] = u16::from((count as u8).min(32));
    let rows = map[1..].as_chunks_mut::<9>().0;
    let (full, partial) = fields.as_chunks::<9>();
    for (row, src) in rows.iter_mut().zip(full) {
        write_row(row, src);
    }
    let remaining = &mut rows[full.len()..];
    remaining.fill(EMPTY_ROW);
    if !partial.is_empty() {
        let mut last = remaining[0];
        last[..partial.len()].copy_from_slice(partial);
        write_row(&mut remaining[0], &last);
    }
}

#[inline(always)]
fn write_row(row: &mut [u16; 9], src: &[u16; 9]) {
    for i in 0..6 {
        let byte = src[i] as u8;
        row[i] = if usize::from(byte) < POSITIONS {
            byte.into()
        } else {
            255
        };
    }
    row[6] = src[6] & 255;
    row[7] = src[7] & if invalid_action(src[8]) { 254 } else { 255 };
    row[8] = src[8];
}

fn counts_as_typing(code: u16) -> bool {
    !(matches!(code, 0x442a..=0x44ff | 0xc001..=0xc010)
        || code & 0xc000 == 0 && (0xe0..=0xe7).contains(&(code as u8)))
}

impl Flight {
    fn resolve(&mut self) {
        self.active = self.exact.take();
        if self.active.is_none() {
            self.members = [0; ROWS];
            self.count = 0;
        }
        self.candidates = 0;
    }

    fn snapshot(&self, rows: Rows) -> State {
        (
            core::array::from_fn(|i| rows[i] & !(self.members[i] | self.owned[i])),
            self.active,
        )
    }

    fn defer(&mut self, rows: Rows) {
        if self.deferred.is_none() && self.released.is_none() {
            self.deferred = Some(self.snapshot(rows));
        }
    }

    fn release_action(&mut self) {
        for (owned, members) in self.owned.iter_mut().zip(self.members) {
            *owned |= members;
        }
        self.members = [0; ROWS];
        self.count = 0;
        self.active = None;
    }
}

impl Chords {
    #[cfg(feature = "host-model")]
    pub fn configured_rows(map: &[u16; 289]) -> impl Iterator<Item = [u16; 9]> + '_ {
        let mut chords = Self::default();
        chords.configure(map, chords.window, chords.idle);
        chords
            .actions
            .into_iter()
            .zip(map[1..].as_chunks::<9>().0)
            .filter_map(|(code, &row)| (code != 0).then_some(row))
    }

    pub fn configure(&mut self, map: &[u16; 289], window: u16, idle: u16) {
        self.window = window.clamp(5, 500);
        self.idle = idle.min(1000);
        self.membership.fill(0);
        self.count = if map[0] <= 32 { map[0] as u8 } else { 0 };
        let f = &mut self.flight;
        if f.active.is_some() {
            f.release_action();
        }
        *f = Flight {
            previous: f.previous,
            owned: f.owned,
            ..Flight::default()
        };
        for (i, record) in map[1..]
            .as_chunks::<9>()
            .0
            .iter()
            .take(self.count.into())
            .enumerate()
        {
            if record[7] & 1 == 0 || record[7] > 255 || record[6] > 255 || invalid_action(record[8])
            {
                continue;
            }
            let positions = &record[..6];
            let mask = 1 << i;
            let mut count = 0;
            for &p in positions {
                if p == 255 {
                    continue;
                }
                let Some(bits) = self.membership.get_mut(p as usize) else {
                    count = 0;
                    break;
                };
                if *bits & mask != 0 {
                    count = 0;
                    break;
                }
                *bits |= mask;
                count += 1;
            }
            if count < 2 {
                for &p in positions {
                    if let Some(bits) = self.membership.get_mut(p as usize) {
                        *bits &= !mask;
                    }
                }
                continue;
            }
            self.sizes[i] = count;
            self.layers[i] = record[6] as u8;
            self.actions[i] = record[8];
        }
    }

    pub fn reset(&mut self) {
        self.flight = Flight::default();
    }

    pub(crate) fn owned_release(&self) -> bool {
        self.flight.owned_release
    }

    pub fn pending(&self) -> bool {
        self.flight.candidates != 0
    }

    pub fn status(&self) -> [u16; 6] {
        let f = &self.flight;
        let (state, pending, active) = if f.active.is_some() {
            (2, 0, f.count)
        } else {
            (u16::from(self.pending()), f.count, 0)
        };
        [
            self.count.into(),
            self.window,
            state,
            pending.into(),
            active.into(),
            self.idle,
        ]
    }

    /// Drain these intermediate states before emitting the state returned by update.
    pub fn take_deferred(&mut self) -> Option<State> {
        self.flight
            .deferred
            .take()
            .or_else(|| self.flight.released.take().map(|rows| (rows, None)))
    }

    pub fn update(&mut self, rows: Rows, layer: u8, now: u32) -> State {
        self.update_mapped(rows, layer, now, |_| 0)
    }

    pub fn update_mapped(
        &mut self,
        rows: Rows,
        layer: u8,
        now: u32,
        mut lookup: impl FnMut(usize) -> u16,
    ) -> State {
        let f = &mut self.flight;
        if self.count == 0 && f.owned == [0; ROWS] {
            f.previous = rows;
            f.owned_release = false;
            return (rows, None);
        }
        f.owned_release = f
            .owned
            .iter()
            .zip(rows)
            .any(|(&owned, down)| owned & !down != 0);
        f.deferred = None;
        f.released = None;
        let released = (0..ROWS).any(|i| f.members[i] & !rows[i] != 0);
        if f.candidates != 0 && (released || f.layer != layer) {
            if f.layer != layer {
                f.exact = None;
            }
            f.resolve();
            if released {
                f.defer(f.previous);
            }
        }
        let ended = f.active.is_some() && released;
        if ended {
            f.release_action();
        }
        let mut held = core::array::from_fn(|i| rows[i] & f.previous[i]);
        for (owned, &down) in f.owned.iter_mut().zip(&rows) {
            *owned &= down;
        }
        if ended && held != rows {
            f.released = Some(f.snapshot(held).0);
        }
        let previous = core::mem::replace(&mut f.previous, rows);
        if self.count != 0 && previous != rows {
            for (row, &bits) in rows.iter().enumerate() {
                let mut presses = bits & !previous[row];
                while presses != 0 {
                    let column = presses.trailing_zeros() as usize;
                    presses &= presses - 1;
                    let position = row * COLUMNS + column;
                    self.press(position, lookup(position), layer, now, held);
                    held[row] |= 1 << column;
                }
            }
        }
        let f = &mut self.flight;
        if f.candidates != 0 && now.wrapping_sub(f.since) > self.window.into() {
            f.resolve();
        }
        f.snapshot(rows)
    }

    fn press(&mut self, position: usize, code: u16, layer: u8, now: u32, held: Rows) {
        let f = &mut self.flight;
        let idle = self.idle == 0
            || f.last_press
                .is_none_or(|last| now.wrapping_sub(last) > self.idle.into());
        if counts_as_typing(code) {
            f.last_press = Some(now);
        }
        if f.active.is_some() {
            return;
        }

        let mut possible = self.membership[position];
        if (53980..=54107).contains(&code) {
            possible = 0;
        }
        let mut live = 0;
        while possible != 0 {
            let i = possible.trailing_zeros() as usize;
            possible &= possible - 1;
            if self.layers[i] == layer {
                live |= 1 << i;
            }
        }
        if f.candidates != 0 && f.candidates & live == 0 {
            f.resolve();
            f.defer(held);
        }
        if f.active.is_some() || live == 0 || (!idle && f.candidates == 0) {
            return;
        }

        if f.candidates == 0 {
            f.candidates = live;
            f.layer = layer;
            f.since = now;
        } else {
            f.candidates &= live;
        }
        f.members[position / COLUMNS] |= 1 << (position % COLUMNS);
        f.count += 1;
        f.exact = None;
        let mut extendable = false;
        let mut remaining = f.candidates;
        while remaining != 0 {
            let i = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            if self.sizes[i] == f.count {
                f.exact.get_or_insert(self.actions[i]);
            } else {
                extendable = true;
            }
        }
        if !extendable {
            f.resolve();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Rows = [0; ROWS];
    const LAST: usize = POSITIONS - 1;

    fn rows(positions: &[usize]) -> Rows {
        let mut out = NONE;
        for &pos in positions {
            out[pos / COLUMNS] |= 1 << (pos % COLUMNS);
        }
        out
    }

    fn chord(positions: &[u16], action: u16) -> [u16; 9] {
        let mut record = [255; 9];
        record[..positions.len()].copy_from_slice(positions);
        record[6..].copy_from_slice(&[0, 1, action]);
        record
    }

    fn configured(records: &[[u16; 9]], idle: u16) -> Chords {
        let mut map = [0; 289];
        map[0] = records.len() as u16;
        map[1..1 + records.len() * 9].copy_from_slice(records.as_flattened());
        let mut c = Chords::default();
        c.configure(&map, 10, idle);
        c
    }

    #[test]
    fn first_release_ends_action_and_held_members_stay_owned() {
        for survivor in [0, LAST] {
            let mut c = configured(&[chord(&[0, LAST as u16], 44)], 0);
            assert_eq!(c.update(rows(&[0]), 0, 0), (NONE, None));
            assert_eq!(c.status(), [1, 10, 1, 1, 0, 0]);
            assert_eq!(c.update(rows(&[0, LAST]), 0, 9), (NONE, Some(44)));
            assert_eq!(c.status(), [1, 10, 2, 0, 2, 0]);
            assert_eq!(
                c.update(rows(&[0, LAST, 21]), 1, 10),
                (rows(&[21]), Some(44))
            );
            assert_eq!(c.update(rows(&[survivor, 21]), 1, 11), (rows(&[21]), None));
            assert_eq!(c.update(rows(&[survivor]), 1, 12), (NONE, None));
            assert_eq!(c.update(NONE, 1, 13), (NONE, None));
            assert_eq!(
                c.update(rows(&[survivor]), 1, 14),
                (rows(&[survivor]), None)
            );
        }
    }

    #[test]
    fn longest_match_then_lowest_map_index_wins() {
        let mut c = configured(
            &[
                chord(&[4, 5], 9),
                chord(&[4, 5], 10),
                chord(&[0, 2, 4, 5, 7, LAST as u16], 11),
            ],
            0,
        );
        assert_eq!(c.update(rows(&[4, 5]), 0, 20), (NONE, None));
        assert!(c.pending());
        assert_eq!(
            c.update(rows(&[0, 2, 4, 5, 7, LAST]), 0, 21),
            (NONE, Some(11))
        );
        c.reset();
        assert_eq!(c.update(rows(&[4, 5]), 0, u32::MAX - 5), (NONE, None));
        assert_eq!(c.update(rows(&[4, 5]), 0, 3), (NONE, None));
        assert_eq!(c.update(rows(&[4, 5]), 0, 4), (NONE, None));
        assert_eq!(c.update(rows(&[4, 5]), 0, 5), (NONE, Some(9)));
        assert!(!c.pending());
    }

    #[test]
    fn fast_tap_and_deferred_chord_emit_press_before_release() {
        let mut c = configured(&[chord(&[1, 2], 4), chord(&[1, 2, 3], 5)], 0);
        c.update(rows(&[1]), 0, 0);
        assert_eq!(c.update(NONE, 0, 1), (NONE, None));
        assert_eq!(c.take_deferred(), Some((rows(&[1]), None)));
        assert_eq!(c.take_deferred(), None);
        c.update(rows(&[1, 2]), 0, 2);
        assert_eq!(c.update(NONE, 0, 3), (NONE, None));
        assert_eq!(c.take_deferred(), Some((NONE, Some(4))));
        assert_eq!(c.take_deferred(), None);
    }

    #[test]
    fn fast_chord_then_same_action_has_an_intermediate_release() {
        let mut c = configured(
            &[chord(&[1, 2], 4), chord(&[1, 2, 3], 5), chord(&[6, 7], 4)],
            0,
        );
        c.update(rows(&[1, 2]), 0, 2);
        assert_eq!(c.update(rows(&[6, 7]), 0, 3), (NONE, Some(4)));
        assert_eq!(c.take_deferred(), Some((NONE, Some(4))));
        assert_eq!(c.take_deferred(), Some((NONE, None)));
        assert_eq!(c.take_deferred(), None);
    }

    #[test]
    fn incompatible_member_and_timeout_flush_without_late_activation() {
        let mut c = configured(&[chord(&[0, 1], 4), chord(&[2, 3], 5)], 0);
        c.update(rows(&[0]), 0, 1);
        assert_eq!(c.update(rows(&[0, 2]), 0, 2), (rows(&[0]), None));
        assert_eq!(c.take_deferred(), Some((rows(&[0]), None)));
        assert_eq!(c.update(rows(&[0, 2]), 0, 12), (rows(&[0]), None));
        assert_eq!(c.update(rows(&[0, 2]), 0, 13), (rows(&[0, 2]), None));
        assert_eq!(c.update(rows(&[0, 2, 3]), 0, 14), (rows(&[0, 2]), None));
        assert_eq!(c.update(rows(&[0, 2, 3]), 0, 25), (rows(&[0, 2, 3]), None));
    }

    #[test]
    fn last_member_in_the_expiry_scan_precedes_window_resolution() {
        let mut c = configured(&[chord(&[0, 1], 4)], 0);
        assert_eq!(c.update(rows(&[0]), 0, 10), (NONE, None));
        assert_eq!(c.update(rows(&[0, 1]), 0, 21), (NONE, Some(4)));
    }

    #[test]
    fn idle_gate_exempts_modifiers_one_shots_and_shifted_layers() {
        for code in [0xe0, 0xe7, 0x442a, 0xc001, 0xc010, 4] {
            let mut c = configured(&[chord(&[2, 3], 4)], 100);
            let matrix = rows(&[0, 2, 3]);
            c.update_mapped(rows(&[0]), 0, 0, |_| code);
            let got = c.update(matrix, 0, 1);
            if code == 4 {
                assert_eq!(got, (matrix, None));
                c.update(NONE, 0, 2);
                assert_eq!(c.update(rows(&[2, 3]), 0, 101), (rows(&[2, 3]), None));
                c.update(NONE, 0, 102);
                assert_eq!(c.update(rows(&[2, 3]), 0, 202), (NONE, Some(4)));
            } else {
                assert_eq!(got, (rows(&[0]), Some(4)));
            }
        }
    }

    #[test]
    fn disabled_malformed_and_ineligible_records_cannot_consume_input() {
        for (field, invalid) in [
            (0, 2),
            (0, 255),
            (1, 80),
            (6, 1),
            (7, 2),
            (8, 0),
            (8, 54115),
            (8, 54370),
        ] {
            let mut record = chord(&[1, 2], 4);
            record[field] = invalid;
            let mut c = configured(&[record], 0);
            let both = rows(&[1, 2]);
            assert_eq!(c.update(both, 0, 0), (both, None));
        }
        for blocked in [53980, 54107] {
            let mut c = configured(&[chord(&[1, 2], 4)], 0);
            let both = rows(&[1, 2]);
            assert_eq!(c.update_mapped(both, 0, 0, |_| blocked), (both, None));
        }
    }

    #[test]
    fn reconfiguration_ends_active_action_without_typing_survivors() {
        let mut c = configured(&[chord(&[1, 2], 4)], 0);
        let both = rows(&[1, 2]);
        assert_eq!(c.update(both, 0, 0), (NONE, Some(4)));
        c.configure(&[0; 289], 0, 2000);
        assert_eq!(c.status(), [0, 5, 0, 0, 0, 1000]);
        assert_eq!(c.update(both, 0, 1), (NONE, None));
        c.update(NONE, 0, 2);
        assert!(c.owned_release());
        assert_eq!(c.update(both, 0, 3), (both, None));
        assert!(!c.owned_release());
    }

    #[test]
    fn enabling_chords_does_not_recapture_held_keys() {
        let mut c = Chords::default();
        let both = rows(&[1, 2]);
        assert_eq!(c.update(both, 0, 0), (both, None));
        let mut map = [0; 289];
        map[0] = 1;
        map[1..10].copy_from_slice(&chord(&[1, 2], 4));
        c.configure(&map, 10, 0);
        assert_eq!(c.update(both, 0, 1), (both, None));
        assert_eq!(c.update(NONE, 0, 2), (NONE, None));
        assert_eq!(c.update(both, 0, 3), (NONE, Some(4)));
    }
}
