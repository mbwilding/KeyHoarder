use super::{RoleEvent, Roles, SUPER, interrupts};
use defy_protocol::ROWS;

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

#[derive(Default)]
pub(super) struct Timeline {
    entries: [Entry; CAPACITY],
    len: usize,
    pub(super) finished: bool,
}

impl Timeline {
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
        self.len != 0
    }

    pub(super) fn pending(&self) -> bool {
        self.entries[..self.len]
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
        self.run_timeline(now);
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
        let actions = self.map[usize::from(entry.code - SUPER)];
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
            self.emit(RoleEvent::Tap(code));
            if twice {
                self.emit(RoleEvent::Tap(code));
            }
        } else {
            self.emit(RoleEvent::Hold(usize::from(entry.position), code));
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

    #[test]
    fn full_timeline_accepts_the_existing_binding_and_drains_after_overflow() {
        let mut r = bindings();
        r.press(SUPER, 0, 1);
        for pos in 1..CAPACITY {
            r.press(Key::LShift as u16, pos, 2);
        }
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
        r.release(10, 153);
        r.scan(297, &[0; ROWS], &[0; ROWS]);
        assert_eq!(r.pop(), Some(Tap(6)));
        assert!(!r.pending());
    }
}
