use super::{ACTIVE, RoleEvent, Roles, SUPER, first_column, interrupts};
use crate::geometry::ROWS;

pub(super) const CAPACITY: usize = 10;
const EDGE_MASK: u8 = 0x0f;

#[derive(Clone, Copy, Default)]
struct Gesture {
    start: u32,
    last: u32,
    down: [u16; ROWS],
    cached: u8,
    edges: u8,
    fast: bool,
    released: bool,
    interrupted: bool,
    settled: bool,
}

impl Gesture {
    fn contains(&self, position: usize) -> bool {
        self.down[position / 16] & (1 << (position % 16)) != 0
    }

    fn press(&mut self, position: usize, now: u32) {
        self.down[position / 16] |= 1 << (position % 16);
        self.edges = (self.edges + 1) & EDGE_MASK;
        self.released = false;
        self.start = now;
        self.last = now;
    }

    fn release(&mut self, position: usize, now: u32) {
        self.down[position / 16] &= !(1 << (position % 16));
        self.edges = (self.edges + 1) & EDGE_MASK;
        self.released = true;
        self.start = now;
    }
}

#[derive(Clone, Copy, Default)]
struct Entry {
    position: u8,
    code: u16,
    gesture: Option<Gesture>,
    deferred: bool,
}

#[derive(Default, Clone, Copy)]
struct Binding {
    start: u32,
    cached: u8,
    edges: u8,
    anchor: u8,
    fast: bool,
}

struct Overflow {
    bindings: [Option<Binding>; ACTIVE],
    positions: [[u8; 16]; ROWS],
    down: [u16; ROWS],
    held: bool,
}

impl Default for Overflow {
    fn default() -> Self {
        Self {
            bindings: [None; ACTIVE],
            positions: [[0; 16]; ROWS],
            down: [0; ROWS],
            held: false,
        }
    }
}

impl Overflow {
    fn press(&mut self, index: usize, position: usize, now: u32) {
        let binding = self.bindings[index].as_mut().unwrap();
        binding.start = now;
        binding.edges = (binding.edges + 1) & EDGE_MASK;
        self.down[position / 16] |= 1 << (position % 16);
        self.positions[position / 16][position % 16] = index as u8;
        self.held = true;
    }

    fn take(&mut self, index: usize) -> [u16; ROWS] {
        self.bindings[index] = None;
        let mut removed = [0; ROWS];
        for (row, mask) in removed.iter_mut().enumerate() {
            let mut bits = self.down[row];
            while bits != 0 {
                let col = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if usize::from(self.positions[row][col]) == index {
                    *mask |= 1 << col;
                }
            }
            self.down[row] &= !*mask;
        }
        self.held = self.down != [0; ROWS];
        removed
    }
}

#[derive(Default)]
pub(super) struct Timeline {
    entries: [Entry; CAPACITY],
    len: usize,
    overflow: Overflow,
    pub(super) finished: bool,
}

impl Timeline {
    pub(super) fn cancel_gestures(&mut self) {
        let mut kept = 0;
        for i in 0..self.len {
            if self.entries[i].gesture.is_none() {
                self.entries[kept] = self.entries[i];
                kept += 1;
            }
        }
        self.len = kept;
        self.overflow = Overflow::default();
    }

    pub(super) fn refresh_binding(&mut self, code: u16, now: u32) {
        if code >= SUPER
            && let Some(entry) = self.entries[..self.len].iter_mut().find(|e| e.code == code)
            && let Some(sk) = &mut entry.gesture
            && sk.released
            && !sk.fast
            && !sk.settled
        {
            sk.last = now;
        }
    }

    pub(super) fn active(&self) -> bool {
        self.len != 0 || self.overflow.held
    }

    pub(super) fn pending(&self) -> bool {
        self.overflow.held
            || self.entries[..self.len]
                .iter()
                .any(|entry| entry.deferred || entry.gesture.is_some_and(|sk| !sk.settled))
    }

    fn remove(&mut self, index: usize) {
        self.entries.copy_within(index + 1..self.len, index);
        self.len -= 1;
    }

    fn append(&mut self, entry: Entry) -> bool {
        if self.len == CAPACITY {
            return false;
        }
        self.entries[self.len] = entry;
        self.len += 1;
        let mut interrupted = false;
        for i in (1..self.len).rev() {
            if interrupts(self.entries[i].code)
                && let Some(sk) = &mut self.entries[i - 1].gesture
                && !sk.settled
            {
                sk.interrupted = true;
                sk.edges = sk.edges.max(2);
                interrupted = true;
            }
        }
        interrupted
    }
}

impl Roles {
    pub(super) fn start_super(&mut self, code: u16, position: usize, now: u32, fast: bool) {
        let timeline = &mut self.timeline;
        let mut gesture = Gesture {
            cached: self.modifiers,
            fast,
            ..Gesture::default()
        };
        let binding = usize::from(code - SUPER);
        if timeline.overflow.bindings[binding].is_some() {
            if !fast {
                timeline.overflow.press(binding, position, now);
                return;
            }
            if timeline.len < CAPACITY {
                gesture.down = timeline.overflow.take(binding);
            }
        }
        if let Some(index) = timeline.entries[..timeline.len]
            .iter()
            .position(|e| e.code == code)
        {
            if let Some(sk) = &mut timeline.entries[index].gesture
                && !sk.settled
            {
                if !fast {
                    sk.press(position, now);
                    return;
                }
                gesture.down = sk.down;
            }
            timeline.remove(index);
        }
        if timeline.len == CAPACITY {
            timeline.overflow.bindings[binding] = Some(Binding {
                cached: self.modifiers,
                anchor: position as u8,
                fast,
                ..Binding::default()
            });
            timeline.overflow.press(binding, position, now);
            return;
        }
        gesture.press(position, now);
        timeline.append(Entry {
            position: position as u8,
            code,
            gesture: Some(gesture),
            deferred: false,
        });
        self.run_timeline(now);
    }

    pub(super) fn follow(&mut self, code: u16, position: usize, now: u32) -> u16 {
        if matches!(code, 17152..=17154 | 53852..=53979) {
            return code;
        }
        let timeline = &mut self.timeline;
        let deferred = timeline.append(Entry {
            code,
            position: position as u8,
            ..Entry::default()
        });
        if deferred {
            timeline.entries[timeline.len - 1].deferred = true;
            self.run_timeline(now);
            0
        } else {
            code
        }
    }

    pub(super) fn release_entry(&mut self, position: usize, now: u32) {
        let timeline = &mut self.timeline;
        let overflow = &mut timeline.overflow;
        let row = position / 16;
        let col = position % 16;
        if overflow.down[row] & (1 << col) != 0 {
            overflow.down[row] &= !(1 << col);
            overflow.held = overflow.down != [0; ROWS];
            let index = usize::from(overflow.positions[row][col]);
            let sk = overflow.bindings[index].as_mut().unwrap();
            sk.edges = (sk.edges + 1) & EDGE_MASK;
            sk.start = now;
            if sk.fast {
                let binding = *sk;
                let down = overflow.take(index);
                let anchor = usize::from(binding.anchor);
                self.send_super(
                    index,
                    binding,
                    down[anchor / 16] & (1 << (anchor % 16)) == 0,
                );
            }
            return;
        }
        let Some(i) = timeline.entries[..timeline.len]
            .iter()
            .position(|e| match &e.gesture {
                Some(sk) => sk.contains(position),
                None => usize::from(e.position) == position,
            })
        else {
            return;
        };
        let entry = &mut timeline.entries[i];
        if let Some(sk) = &mut entry.gesture
            && !sk.settled
        {
            sk.release(position, now);
            self.run_timeline(now);
        } else {
            let removed = *entry;
            timeline.remove(i);
            if removed.deferred {
                self.emit(RoleEvent::Tap(removed.code));
            }
        }
    }

    pub(super) fn scan_timeline(
        &mut self,
        now: u32,
        rows: &[u16; ROWS],
        queued_release: Option<usize>,
    ) {
        self.timeline.finished = false;
        let mut index = 0;
        while index < self.timeline.len {
            let entry = &mut self.timeline.entries[index];
            let position = usize::from(entry.position);
            let down = rows[position / 16] & (1 << (position % 16)) != 0;
            if let Some(sk) = &mut entry.gesture {
                let mut hold = false;
                let held = (down && sk.contains(position))
                    || queued_release.is_some_and(|p| sk.contains(p))
                    || sk
                        .down
                        .iter()
                        .zip(rows)
                        .any(|(active, row)| active & row != 0);
                if !sk.settled && (down || held) {
                    sk.last = now;
                    if held && now.wrapping_sub(sk.start) > u32::from(self.sk[3]) {
                        sk.settled = true;
                        hold = true;
                    }
                }
                if hold {
                    self.super_action(index, !down);
                }
            } else if !down {
                let deferred = entry.deferred.then_some(entry.code);
                self.timeline.remove(index);
                if let Some(code) = deferred {
                    self.emit(RoleEvent::Tap(code));
                }
                continue;
            }
            index += 1;
        }
        if self.timeline.overflow.held {
            self.scan_overflow(now, rows, queued_release);
        }
        self.run_timeline(now);
    }

    fn scan_overflow(&mut self, now: u32, rows: &[u16; ROWS], queued_release: Option<usize>) {
        for (row, &keys) in rows.iter().enumerate() {
            let mut bits = self.timeline.overflow.down[row];
            while bits != 0 {
                let col = first_column(bits);
                bits &= !(1 << col);
                if keys & (1 << col) == 0 && queued_release != Some(row * 16 + col) {
                    continue;
                }
                let overflow = &mut self.timeline.overflow;
                let index = usize::from(overflow.positions[row][col]);
                if let Some(binding) = overflow.bindings[index]
                    && now.wrapping_sub(binding.start) > u32::from(self.sk[3])
                {
                    overflow.take(index);
                    let anchor = usize::from(binding.anchor);
                    self.send_super(
                        index,
                        binding,
                        rows[anchor / 16] & (1 << (anchor % 16)) == 0,
                    );
                }
            }
        }
    }

    pub(super) fn run_timeline(&mut self, now: u32) {
        if self.timeline.finished {
            return;
        }
        let mut earlier = false;
        for index in 0..self.timeline.len {
            let entry = &self.timeline.entries[index];
            if let Some(sk) = &entry.gesture {
                let timed_out =
                    sk.released && !sk.fast && now.wrapping_sub(sk.last) > u32::from(self.sk[1]);
                if !sk.settled
                    && (timed_out || (!earlier && (sk.interrupted || sk.fast && sk.released)))
                {
                    self.super_action(index, !sk.contains(usize::from(entry.position)));
                } else {
                    earlier = true;
                    continue;
                }
            } else if earlier {
                continue;
            } else if entry.deferred {
                self.emit(RoleEvent::Hold(usize::from(entry.position), entry.code));
            }
            self.timeline.remove(index);
            self.timeline.finished = true;
            break;
        }
    }

    fn super_action(&mut self, index: usize, pulse: bool) {
        let entry = self.timeline.entries[index];
        let Some(sk) = entry.gesture else { return };
        self.send_super(
            usize::from(entry.code - SUPER),
            Binding {
                start: sk.start,
                cached: sk.cached,
                edges: sk.edges,
                anchor: entry.position,
                fast: sk.fast,
            },
            pulse,
        );
    }

    fn send_super(&mut self, index: usize, sk: Binding, pulse: bool) {
        let actions = self.map[index];
        let (code, twice) = match sk.edges {
            0 => return,
            1 => (actions[1], false),
            2 => (actions[0], false),
            3 => (actions[2], false),
            5 => (actions[4], false),
            _ if actions[3] == 1 => (actions[0], true),
            _ => (actions[3], false),
        };
        if matches!(code, 0 | 1 | u16::MAX) {
            return;
        }
        self.record(code, sk.start);
        if sk.cached != 0 {
            self.emit(RoleEvent::Modifiers(sk.cached));
        }
        if pulse {
            self.emit(if twice {
                RoleEvent::TapTwice(code)
            } else {
                RoleEvent::Tap(code)
            });
        } else {
            self.emit(RoleEvent::Hold(usize::from(sk.anchor), code));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Key;
    use RoleEvent::{Hold, Tap};

    fn bindings() -> Roles {
        let mut r = Roles::default();
        let mut map = [u16::MAX; 774];
        for (i, actions) in map[..72].as_chunks_mut::<6>().0.iter_mut().enumerate() {
            let tap = 4 + 2 * i as u16;
            *actions = [tap, tap + 1, 9, 10, 11, 1];
        }
        r.set_map(&map);
        r
    }

    #[test]
    fn map_reload_cancels_pending_taps_and_undecided_holds_even_for_unchanged_rows() {
        let mut r = bindings();
        let mut map = [u16::MAX; 774];
        map[..6].copy_from_slice(&[4, 5, 9, 10, 11, 1]);
        r.press(SUPER, 0, 1);
        r.release(0, 2);
        r.press(SUPER, 79, 3);
        r.set_map(&map);
        assert!(!r.pending());
        let down = [0, 0, 0, 0, 1 << 15];
        r.scan(300, &down, &down);
        r.release(79, 301);
        r.scan(500, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), None);

        r.press(SUPER, 79, 501);
        r.release(79, 502);
        r.scan(646, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.pop(), None);
    }

    #[test]
    fn map_reload_keeps_deferred_typing_and_physical_modifier_cache() {
        let mut r = bindings();
        r.press(Key::LShift as u16, 2, 1);
        r.press(SUPER, 0, 2);
        assert_eq!(r.press(Key::B as u16, 1, 3), 0);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Hold(0, 4)));
        let mut map = [u16::MAX; 774];
        map[..6].copy_from_slice(&[10, 11, 12, 13, 14, 1]);
        r.set_map(&map);
        let down = [7, 0, 0, 0, 0];
        r.scan(4, &down, &down);
        assert_eq!(r.pop(), Some(Hold(1, Key::B as u16)));
        assert_eq!(r.pop(), None);
        r.release(0, 5);
        r.press(SUPER, 0, 6);
        r.release(0, 7);
        r.scan(151, &[6, 0, 0, 0, 0], &[6, 0, 0, 0, 0]);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Tap(10)));
        assert_eq!(r.pop(), None);
    }

    #[test]
    fn aliases_share_the_edge_counter_and_wait_for_the_last_release() {
        for (first, second) in [(0, 79), (79, 0)] {
            for [up, last] in [[first, second], [second, first]] {
                let mut r = bindings();
                r.press(SUPER, first, 1);
                r.press(SUPER, second, 2);
                assert_eq!(r.timeline.len, 1);
                let both = [1, 0, 0, 0, 0x8000];
                let mut one = both;
                one[up / 16] = 0;
                r.scan(10, &one, &both);
                r.release(up, 10);
                r.scan(160, &one, &one);
                assert_eq!(r.pop(), None);
                let empty = [0; ROWS];
                r.scan(161, &empty, &one);
                r.release(last, 161);
                r.scan(305, &empty, &empty);
                assert_eq!(r.pop(), None);
                r.scan(306, &empty, &empty);
                assert_eq!(r.pop(), Some(Tap(10)));
                assert!(!r.pending());
            }
        }
    }

    #[test]
    fn two_down_edges_select_the_tap_action_at_the_original_address() {
        for interrupt in [false, true] {
            let mut r = bindings();
            r.press(SUPER, 79, 1);
            r.press(SUPER, 0, 2);
            if interrupt {
                r.press(7, 1, 3);
            } else {
                let down = [1, 0, 0, 0, 0x8000];
                r.scan(239, &down, &down);
            }
            assert_eq!(r.pop(), Some(Hold(79, 4)));
        }
    }

    #[test]
    fn first_alias_release_restarts_the_shared_hold_timer() {
        for (up, expected) in [(0, Tap(9)), (79, Hold(0, 9))] {
            let mut r = bindings();
            r.press(SUPER, 0, 1);
            r.press(SUPER, 79, 2);
            r.release(up, 10);
            let mut down = [1, 0, 0, 0, 0x8000];
            down[up / 16] = 0;
            r.scan(246, &down, &down);
            assert_eq!(r.pop(), None);
            r.scan(247, &down, &down);
            assert_eq!(r.pop(), Some(expected));
            r.release(79 - up, 248);
            assert!(!r.pending());
        }
    }

    #[test]
    fn fast_alias_rearms_at_the_new_position_and_accepts_either_release() {
        for (up, expected) in [(0, Hold(79, 4)), (79, Tap(4))] {
            let mut r = bindings();
            r.map[0] = [4, 5, 1, 1, 1];
            r.press(SUPER, 0, 1);
            r.press(SUPER, 79, 2);
            r.release(up, 3);
            assert_eq!(r.pop(), Some(expected));
            r.release(79 - up, 4);
            assert!(!r.pending());
        }
    }

    #[test]
    fn rapid_fast_alias_releases_behind_an_older_superkey_still_drain() {
        let mut r = bindings();
        r.map[4] = [6, 7, 1, 1, 1];
        r.press(SUPER, 0, 0);
        r.press(SUPER + 4, 1, 1);
        r.press(SUPER + 4, 79, 2);
        r.release(1, 3);
        r.release(79, 4);
        r.release(0, 5);
        assert_eq!(r.pop(), None);
        r.scan(145, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), Some(Tap(4)));
        r.scan(146, &[0; ROWS], &[0; ROWS]);
        assert!(!r.pending());
    }

    #[test]
    fn shared_edge_count_wraps_after_sixteen_edges() {
        let mut r = bindings();
        for i in 0..8 {
            r.press(SUPER, i, i as u32);
        }
        for i in 0..8 {
            r.release(i, 10 + i as u32);
        }
        r.scan(200, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), None);
        assert!(!r.pending());
    }

    #[test]
    fn younger_hold_is_independent_of_an_older_tap_deadline() {
        let mut r = bindings();
        r.configure([0; 4], [500, 100, 20, 10, 80]);
        r.press(SUPER, 0, 0);
        r.press(SUPER + 4, 1, 1);
        r.release(0, 2);
        r.scan(12, &[2, 0, 0, 0, 0], &[2, 0, 0, 0, 0]);
        assert_eq!(r.pop(), Some(Hold(1, 13)));
        r.release(1, 13);
        r.scan(101, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert!(!r.pending());
    }

    #[test]
    fn younger_released_superkey_can_expire_first() {
        let mut r = bindings();
        r.press(SUPER, 0, 0);
        r.press(SUPER + 4, 1, 1);
        r.scan(2, &[1, 0, 0, 0, 0], &[3, 0, 0, 0, 0]);
        r.release(1, 2);
        r.scan(6, &[0; 5], &[1, 0, 0, 0, 0]);
        r.release(0, 6);
        r.scan(147, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(12)));
        r.scan(151, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert!(!r.pending());
    }

    #[test]
    fn held_modifier_shields_only_its_immediate_predecessor() {
        let mut r = bindings();
        r.press(SUPER, 0, 0);
        r.press(Key::LShift as u16, 1, 1);
        r.press(SUPER + 1, 2, 2);
        assert_eq!(r.press(9, 3, 3), 0);
        assert_eq!(r.pop(), None);
        r.release(0, 4);
        r.scan(145, &[14, 0, 0, 0, 0], &[14, 0, 0, 0, 0]);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.pop(), None);
        r.scan(146, &[14, 0, 0, 0, 0], &[14, 0, 0, 0, 0]);
        assert_eq!(r.pop(), None);
        r.scan(147, &[14, 0, 0, 0, 0], &[14, 0, 0, 0, 0]);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Hold(2, 6)));
        r.scan(148, &[14, 0, 0, 0, 0], &[14, 0, 0, 0, 0]);
        assert_eq!(r.pop(), Some(Hold(3, 9)));
        assert!(!r.pending());
    }

    #[test]
    fn full_timeline_keeps_ordinary_keys_and_reset_cancels_every_entry() {
        let mut r = bindings();
        r.press(SUPER, 0, 0);
        for pos in 1..CAPACITY {
            assert_eq!(r.press(Key::LShift as u16, pos, 1), Key::LShift as u16);
        }
        assert_eq!(r.timeline.len, CAPACITY);
        assert_eq!(r.press(9, CAPACITY, 2), 9);
        r.reset();
        r.scan(500, &[0; 5], &[0; 5]);
        assert!(!r.pending());
        assert_eq!(r.pop(), None);
    }

    fn full_timeline() -> Roles {
        let mut r = bindings();
        r.press(SUPER, 0, 1);
        for pos in 1..CAPACITY {
            r.press(Key::LShift as u16, pos, 2);
        }
        r
    }

    #[test]
    fn map_reload_discards_overflow_even_if_the_gesture_has_been_released() {
        let mut r = full_timeline();
        r.press(SUPER + 1, 10, 3);
        r.release(10, 4);
        r.press(SUPER + 2, 11, 5);
        r.set_map(&[u16::MAX; 774]);
        assert!(!r.pending());
        assert!(r.timeline.overflow.bindings.iter().all(Option::is_none));
        r.release(11, 6);
        r.scan(300, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), None);
    }

    #[test]
    fn untracked_fast_release_bypasses_earlier_superkeys() {
        let mut r = full_timeline();
        r.map[1] = [6, 7, 1, 1, 1];
        r.press(SUPER + 1, 10, 3);
        r.release(10, 4);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Tap(6)));
        assert_eq!(r.timeline.len, CAPACITY);
        assert_eq!(r.pop(), None);
        assert!(r.timeline.overflow.bindings[1].is_none());
    }

    #[test]
    fn overflow_alias_rearms_after_a_slot_opens_and_reset_forgets_both() {
        let mut r = full_timeline();
        r.map[1] = [6, 7, 1, 1, 1];
        r.press(SUPER + 1, 10, 3);
        r.release(1, 4);
        r.press(SUPER + 1, 79, 5);
        assert_eq!(r.timeline.len, CAPACITY);
        assert!(!r.timeline.overflow.held);
        r.release(10, 6);
        assert_eq!(r.pop(), None);
        r.press(SUPER + 2, 11, 7);
        assert!(r.timeline.overflow.held);
        r.reset();
        assert!(!r.timeline.active());
        assert!(r.timeline.overflow.bindings.iter().all(Option::is_none));
    }

    #[test]
    fn untracked_holds_fire_once_and_survive_an_empty_timeline() {
        let mut r = full_timeline();
        r.map[1] = [6, 7, 1, 1, 1];
        r.press(SUPER + 1, 10, 3);
        r.press(SUPER + 2, 79, 3);
        for pos in 0..CAPACITY {
            r.release(pos, 4);
        }
        let down = [1 << 10, 0, 0, 0, 1 << 15];
        r.scan(239, &down, &down);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.timeline.len, 0);
        assert!(r.pending());
        assert_eq!(r.pop(), None);
        r.scan(240, &down, &down);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Hold(10, 7)));
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Hold(79, 9)));
        r.scan(500, &down, &down);
        r.release(10, 501);
        r.release(79, 502);
        assert_eq!(r.pop(), None);
        assert!(!r.pending());
    }

    #[test]
    fn full_timeline_keeps_ordinary_overflow_enabled_until_hold() {
        let mut r = full_timeline();
        assert_eq!(r.press(SUPER + 1, 10, 3), 0);
        assert_eq!(r.press(7, 11, 4), 7);
        r.press(SUPER, 79, 5);
        assert_eq!(r.timeline.len, CAPACITY);
        for pos in 0..12 {
            r.release(pos, 6);
        }
        r.release_modifier(Key::LShift as u16);
        r.release(79, 7);
        r.scan(150, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), Some(Tap(10)));
        assert_eq!(r.timeline.len, 0);
        assert!(!r.pending());
        r.scan(151, &[0; ROWS], &[0; ROWS]);
        r.press(SUPER + 1, 10, 152);
        assert_eq!(r.timeline.len, 0);
        let down = [1 << 10, 0, 0, 0, 0];
        r.scan(389, &down, &down);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Hold(10, 9)));
        r.release(10, 390);
        r.press(SUPER + 1, 10, 391);
        r.release(10, 392);
        r.scan(536, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), Some(Tap(6)));
        assert!(!r.pending());
    }
}
