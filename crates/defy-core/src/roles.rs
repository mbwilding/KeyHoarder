mod timeline;

use crate::hid::Key;

const SUPER: u16 = 53980;
const MODIFIER: u16 = 0xc011;
const LAYER: u16 = 0xc812;
const ACTIVE: usize = 70;
pub(crate) const CAPACITY: usize = 8;
const EVENT_CAPACITY: usize = 2 * timeline::CAPACITY + 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RoleEvent {
    Modifiers(u8),
    Tap(u16),
    Hold(usize, u16),
    Chord {
        position: usize,
        code: u16,
        modifier: u16,
    },
}

#[derive(Clone, Copy)]
enum Role {
    Plain(u16),
    Dual(u16, u16),
    Super(bool),
}

#[derive(Clone, Copy, Default)]
struct Press {
    code: u16,
    position: usize,
    start: u32,
    timestamp: u32,
    released: bool,
    modifier: u16,
}

pub(crate) struct Roles {
    map: [[u16; 5]; ACTIVE],
    qu: [u16; 4],
    sk: [u16; 5],
    prior: Option<u32>,
    modifiers: u8,
    timeline: timeline::Timeline,
    queue: [Press; CAPACITY],
    length: usize,
    events: [Option<RoleEvent>; EVENT_CAPACITY],
    count: usize,
}

impl Default for Roles {
    fn default() -> Self {
        Self {
            map: [[1; 5]; ACTIVE],
            qu: [250, 80, 50, 75],
            sk: [500, 144, 20, 236, 80],
            prior: None,
            modifiers: 0,
            timeline: Default::default(),
            queue: [Press::default(); CAPACITY],
            length: 0,
            events: [None; EVENT_CAPACITY],
            count: 0,
        }
    }
}

#[inline]
pub(crate) fn first_column(bits: u16) -> usize {
    let left = bits.trailing_zeros();
    let right = bits.leading_zeros();
    if left <= right {
        left as usize
    } else {
        15 - right as usize
    }
}

fn first_change(
    previous: &[u16; defy_protocol::ROWS],
    rows: &[u16; defy_protocol::ROWS],
) -> Option<usize> {
    let row = (0..rows.len()).find(|&i| previous[i] != rows[i])?;
    let col = first_column(previous[row] ^ rows[row]);
    Some(row * 16 + col)
}

fn layer(code: u16) -> bool {
    matches!(code, 17450..=17459 | 17492..=17501)
}

fn modifier_mask(code: u16) -> u8 {
    match code as u8 {
        0xe0 | 0xe4 => 1,
        0xe1 | 0xe5 => 2,
        0xe2 => 4,
        0xe3 | 0xe7 => 8,
        0xe6 => 64,
        _ => 0,
    }
}

fn interrupts(code: u16) -> bool {
    // The stock range search misses layer locks in its unsorted table.
    modifier_mask(code) == 0 && !matches!(code, 256..=7935 | 17450..=17459)
}

impl Roles {
    pub(crate) fn configure(&mut self, qu: [u16; 4], sk: [u16; 5]) {
        self.qu = qu;
        self.sk = sk;
    }

    pub(crate) fn set_map(&mut self, map: &[u16; 774]) {
        for (index, &[tap, hold, a, b, c, extra]) in
            map.as_chunks::<6>().0[..ACTIVE].iter().enumerate()
        {
            if tap == u16::MAX && [hold, a, b, c, extra] == [u16::MAX; 5] {
                self.map[index..].fill([1; 5]);
                break;
            }
            self.map[index] = [tap, hold, a, b, c];
        }
    }

    pub(crate) fn reset(&mut self) {
        self.prior = None;
        self.modifiers = 0;
        self.timeline = Default::default();
        self.length = 0;
        self.count = 0;
    }

    pub(crate) fn pending(&self) -> bool {
        self.length > 0 || self.count > 0 || (self.timeline.active() && self.timeline.pending())
    }

    pub(crate) fn superkey_edge(&self, code: u16) -> bool {
        self.timeline.active() || matches!(self.role(code), Role::Super(_))
    }

    pub(crate) fn pop(&mut self) -> Option<RoleEvent> {
        if self.count == 0 {
            return None;
        }
        let event = self.events[0];
        self.events.copy_within(1..self.count, 0);
        self.count -= 1;
        event
    }

    fn emit(&mut self, event: RoleEvent) {
        if let Some(slot) = self.events.get_mut(self.count) {
            *slot = Some(event);
            self.count += 1;
        }
    }

    fn role(&self, code: u16) -> Role {
        match code {
            MODIFIER..=0xc811 => {
                let offset = code - MODIFIER;
                Role::Dual(offset & 127, 0xe0 + (offset >> 8))
            }
            LAYER..=0xd012 => {
                let offset = code - LAYER;
                Role::Dual(offset & 127, 17450 + (offset >> 8))
            }
            SUPER..=54107 => {
                let Some(&actions) = self.map.get(usize::from(code - SUPER)) else {
                    return Role::Plain(0);
                };
                let [tap, hold, a, b, c] = actions;
                if actions == [1; 5] {
                    return Role::Plain(0);
                }
                let fast = tap != 1 && hold != 1 && [a, b, c] == [1; 3];
                if fast
                    && !(17492..=17501).contains(&tap)
                    && !(0xe0..=0xe7).contains(&(tap & 255))
                    && ((0xe0..=0xe7).contains(&hold) || layer(hold))
                {
                    let hold = if hold >= 17492 { hold - 42 } else { hold };
                    Role::Dual(tap, hold)
                } else {
                    Role::Super(fast)
                }
            }
            _ => Role::Plain(code),
        }
    }

    fn record(&mut self, code: u16, now: u32) {
        if matches!(code, 4..=0x27 | 0x2d..=0x38) {
            self.prior = Some(now);
        }
    }

    fn recent(&self, now: u32) -> bool {
        self.prior
            .is_some_and(|time| now.wrapping_sub(time) <= u32::from(self.qu[3]))
    }

    pub(crate) fn press(&mut self, code: u16, position: usize, now: u32) -> u16 {
        if self.length == 0 && !self.timeline.active() && code < Key::LCtrl as u16 {
            self.record(code, now);
            return code;
        }
        self.tick(now);
        if self.length == 0 {
            match self.role(code) {
                Role::Super(fast) => {
                    self.start_super(code, position, now, fast);
                    return 0;
                }
                Role::Plain(key) => {
                    self.modifiers |= modifier_mask(key);
                    self.record(key, now);
                    return if self.timeline.active() {
                        self.follow(key, position, now)
                    } else {
                        key
                    };
                }
                Role::Dual(tap, _) if self.recent(now) => {
                    self.record(tap, now);
                    return tap;
                }
                _ => {}
            }
        }
        self.queue[self.length] = Press {
            code,
            position,
            start: now,
            timestamp: now,
            ..Press::default()
        };
        self.length += 1;
        self.tick(now);
        0
    }

    pub(crate) fn release_modifier(&mut self, code: u16) {
        self.modifiers &= !modifier_mask(code);
    }

    pub(crate) fn release(&mut self, position: usize, now: u32) {
        if self.timeline.active() {
            self.release_entry(position, now);
        }
        if let Some(key) = self.queue[..self.length]
            .iter_mut()
            .find(|k| k.position == position && !k.released)
        {
            key.released = true;
            key.timestamp = now;
        }
        self.tick(now);
    }

    #[cfg(test)]
    fn scan(
        &mut self,
        now: u32,
        rows: &[u16; defy_protocol::ROWS],
        previous: &[u16; defy_protocol::ROWS],
    ) {
        self.scan_mapped(now, rows, previous, |_| 0);
    }

    pub(crate) fn scan_mapped(
        &mut self,
        now: u32,
        rows: &[u16; defy_protocol::ROWS],
        previous: &[u16; defy_protocol::ROWS],
        lookup: impl FnOnce(usize) -> u16,
    ) {
        if self.timeline.active() {
            let mut release = None;
            if let Some(pos) = first_change(previous, rows) {
                if rows[pos / 16] & (1 << (pos % 16)) == 0 {
                    release = Some(pos);
                } else {
                    self.timeline.refresh_binding(lookup(pos), now);
                }
            }
            self.scan_timeline(now, rows, release);
        } else {
            self.timeline.finished = false;
        }
        self.tick(now);
    }

    fn tick(&mut self, now: u32) {
        while self.length > 0 {
            let full = self.length >= CAPACITY / 2
                && self.length
                    + self.queue[..self.length]
                        .iter()
                        .filter(|key| key.released)
                        .count()
                    >= CAPACITY;
            if !self.resolve(now, full) {
                break;
            }
        }
    }

    fn resolve(&mut self, now: u32, force: bool) -> bool {
        let key = self.queue[0];
        let elapsed = now.wrapping_sub(key.start);
        let rest = &self.queue[1..self.length];
        let tap = key.released;
        let mut relook = false;
        let mut modifier = 0;
        let code = match self.role(key.code) {
            Role::Plain(code) => code,
            Role::Super(fast) => {
                self.length -= 1;
                self.queue.copy_within(1..=self.length, 0);
                self.start_super(key.code, key.position, key.start, fast);
                if tap {
                    self.release_entry(key.position, now);
                }
                return true;
            }
            Role::Dual(primary, hold) => {
                let delayed = match (key.released, rest.first(), self.qu[1]) {
                    (true, Some(next), threshold) if threshold > 0 => {
                        let overlap = key.timestamp.wrapping_sub(next.start);
                        overlap <= elapsed
                            && now.wrapping_sub(next.start)
                                <= overlap.saturating_mul(100) / u32::from(threshold)
                    }
                    _ => false,
                };
                let chord =
                    elapsed > u32::from(self.qu[2]) && rest.iter().any(|other| other.released);
                if self.recent(key.start) || (tap && !delayed) {
                    primary
                } else if chord || (!force && elapsed > u32::from(self.qu[0])) {
                    relook = !tap && layer(hold);
                    modifier = hold;
                    hold
                } else if force {
                    primary
                } else {
                    return false;
                }
            }
        };
        self.length -= 1;
        self.queue.copy_within(1..=self.length, 0);
        self.record(code, key.start);
        if !tap {
            self.modifiers |= modifier_mask(code);
        }
        if !matches!(code, 0 | 1) && (code != u16::MAX || (!tap && key.code == u16::MAX)) {
            if !tap {
                self.emit(RoleEvent::Hold(key.position, code));
            } else if key.modifier != 0 {
                self.emit(RoleEvent::Chord {
                    position: key.position,
                    code,
                    modifier: key.modifier,
                });
            } else if modifier == 0 {
                self.emit(RoleEvent::Tap(code));
            }
        }
        for other in &mut self.queue[..self.length] {
            if other.released && modifier != 0 {
                other.modifier = modifier;
            } else if relook {
                other.code = u16::MAX;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoleEvent::{Chord, Hold, Tap};

    fn configured(actions: [u16; 5]) -> Roles {
        let mut roles = Roles::default();
        let mut map = [u16::MAX; 774];
        map[..5].copy_from_slice(&actions);
        roles.set_map(&map);
        roles
    }

    #[test]
    fn dual_usage_hold_tap_and_prior_interval() {
        let mut r = Roles::default();
        let code = MODIFIER + 0x604;
        assert_eq!(r.press(code, 0, 100), 0);
        r.tick(350);
        assert_eq!(r.pop(), None);
        r.tick(351);
        assert_eq!(r.pop(), Some(Hold(0, 0xe6)));
        r.release(0, 400);
        assert_eq!(r.pop(), None);
        r.press(code, 0, 420);
        r.release(0, 430);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.press(code, 0, 495), 4);
        assert!(!r.pending());
        assert_eq!(r.press(code, 1, 571), 0);
        assert!(r.pending());
    }

    #[test]
    fn rollover_and_short_chord_produce_distinct_reports() {
        let mut r = configured([4, 0xe1, 1, 1, 1]);
        r.press(SUPER, 0, 100);
        assert_eq!(r.press(5, 1, 180), 0);
        r.release(0, 220);
        r.tick(230);
        assert_eq!(r.pop(), None);
        r.tick(231);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.pop(), Some(Hold(1, 5)));
        r.release(1, 242);
        r.press(SUPER, 0, 300);
        r.press(5, 1, 380);
        r.release(0, 420);
        r.release(1, 425);
        assert_eq!(
            r.pop(),
            Some(Chord {
                position: 1,
                code: 5,
                modifier: 0xe1
            })
        );
        assert!(!r.pending());
    }

    #[test]
    fn minimum_hold_and_queue_limit() {
        let mut r = Roles::default();
        r.press(MODIFIER + 4, 0, 0);
        r.press(6, 2, 10);
        r.release(2, 20);
        r.tick(50);
        assert_eq!(r.pop(), None);
        r.tick(51);
        assert_eq!(r.pop(), Some(Hold(0, 0xe0)));
        assert_eq!(
            r.pop(),
            Some(Chord {
                position: 2,
                code: 6,
                modifier: 0xe0
            })
        );
        r.reset();
        r.press(MODIFIER + 4, 0, 1);
        for i in 1..CAPACITY {
            r.press(5, i, 1);
        }
        assert_eq!(r.pop(), Some(Hold(0, 4)));
        for i in 1..CAPACITY {
            assert_eq!(r.pop(), Some(Hold(i, 5)));
        }
        assert!(!r.pending());
    }

    #[test]
    fn queued_releases_count_towards_the_eight_edge_limit() {
        let mut r = Roles::default();
        r.press(MODIFIER + 4, 0, 0);
        for pos in 1..=3 {
            r.press(4 + pos as u16, pos, 10);
            r.release(pos, 20);
        }
        assert_eq!(r.pop(), None);
        r.press(8, 4, 30);
        assert_eq!(r.pop(), Some(Hold(0, 4)));
        for code in 5..=7 {
            assert_eq!(r.pop(), Some(Tap(code)));
        }
        assert_eq!(r.pop(), Some(Hold(4, 8)));
        assert!(!r.pending());
    }

    #[test]
    fn eighth_edge_checks_chord_before_forcing_primary() {
        for (now, expected) in [(50, 4), (51, 0xe0)] {
            let mut r = Roles::default();
            r.press(MODIFIER + 4, 0, 0);
            for pos in 1..=6 {
                r.press(4 + pos as u16, pos, 10);
            }
            assert_eq!(r.pop(), None);
            r.release(1, now);
            assert_eq!(r.pop(), Some(Hold(0, expected)));
        }
    }

    #[test]
    fn layer_holds_relookup_keys_across_timer_wrap() {
        let mut r = Roles::default();
        r.press(LAYER + 0x204, 7, u32::MAX - 100);
        r.press(8, 3, 10);
        r.tick(150);
        assert_eq!(r.pop(), Some(Hold(7, 17452)));
        assert_eq!(r.pop(), Some(Hold(3, u16::MAX)));
        assert!(!r.pending());
    }

    #[test]
    fn superkey_actions_use_press_and_last_held_deadlines() {
        for (taps, hold, event) in [
            (1, false, Tap(4)),
            (0, true, Hold(7, 5)),
            (1, true, Hold(7, 6)),
            (2, false, Tap(7)),
            (2, true, Hold(7, 8)),
        ] {
            let mut r = configured([4, 5, 6, 7, 8]);
            for i in 0..taps {
                assert_eq!(r.press(SUPER, 7, i * 50), 0);
                r.scan(i * 50 + 17, &[128, 0, 0, 0, 0], &[0; 5]);
                r.release(7, i * 50 + 20);
            }
            let deadline = if hold {
                r.press(SUPER, 7, taps * 50);
                taps * 50 + 236
            } else {
                (taps - 1) * 50 + 17 + 144
            };
            let rows = [if hold { 128 } else { 0 }, 0, 0, 0, 0];
            r.scan(deadline, &rows, &rows);
            assert_eq!(r.pop(), None);
            r.scan(deadline + 1, &rows, &rows);
            assert_eq!(r.pop(), Some(event));
            r.release(7, deadline + 2);
            assert!(!r.pending());
        }
    }

    #[test]
    fn direct_release_bypasses_restoration_when_another_edge_is_queued() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(SUPER, 31, 0);
        r.scan(236, &[0, 0x8000, 0, 0, 0], &[0; 5]);
        r.scan(237, &[1, 0, 0, 0, 0], &[0, 0x8000, 0, 0, 0]);
        r.release(31, 237);
        r.scan(380, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), None);
        r.scan(381, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert!(!r.pending());

        r.press(SUPER, 31, 500);
        r.scan(800, &[1, 0, 0, 0, 0], &[0, 0x8000, 0, 0, 0]);
        r.release(31, 800);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert!(!r.pending());
    }

    #[test]
    fn repeat_press_on_expiry_scan_refreshes_the_tap_clock_across_wrap() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(SUPER, 0, u32::MAX - 105);
        r.scan(u32::MAX - 100, &[1, 0, 0, 0, 0], &[0; 5]);
        r.scan(u32::MAX - 99, &[0; 5], &[0; 5]);
        r.release(0, u32::MAX - 99);
        r.scan(43, &[0; 5], &[0; 5]);
        r.scan(44, &[1, 0, 0, 0, 0], &[0; 5]);
        r.press(SUPER, 0, 44);
        r.scan(46, &[0; 5], &[0; 5]);
        r.release(0, 46);
        r.scan(188, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), None);
        r.scan(189, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(7)));
        assert!(!r.pending());
    }

    #[test]
    fn fast_superkeys_interrupts_double_tap_fallback_and_reset() {
        let mut r = configured([0x0804, 5, 1, 1, 1]);
        r.press(SUPER, 2, 0);
        r.release(2, 25);
        assert_eq!(r.pop(), Some(Tap(0x0804)));
        let mut r = configured([4, 5, 6, 1, 8]);
        r.press(SUPER, 2, 0);
        r.release(2, 25);
        r.press(SUPER, 2, 50);
        r.release(2, 75);
        assert_eq!(r.press(0xe1, 3, 100), 0xe1);
        assert_eq!(r.pop(), None);
        assert_eq!(r.press(9, 4, 105), 9);
        assert_eq!(r.pop(), None);
        r.release(4, 106);
        r.release_modifier(0xe1);
        r.release(3, 107);
        assert_eq!(r.press(9, 4, 108), 0);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.pop(), Some(Tap(4)));
        r.scan(109, &[16, 0, 0, 0, 0], &[0; 5]);
        assert_eq!(r.pop(), Some(Hold(4, 9)));
        r.press(SUPER, 2, 150);
        r.reset();
        r.tick(400);
        assert!(!r.pending());
        assert_eq!(r.press(SUPER, 2, 402), 0);
        assert!(r.pending());
    }

    #[test]
    fn interruption_keeps_the_stock_press_count_and_defers_the_letter() {
        for (completed, expected) in [(0, 4), (1, 6), (2, 8)] {
            let mut r = configured([4, 5, 6, 7, 8]);
            for i in 0..completed {
                r.press(SUPER, 0, i * 10);
                r.release(0, i * 10 + 5);
            }
            r.press(SUPER, 0, 30);
            assert_eq!(r.press(9, 1, 31), 0);
            assert_eq!(r.pop(), Some(Hold(0, expected)));
            assert_eq!(r.pop(), None);
            r.scan(32, &[3, 0, 0, 0, 0], &[0; 5]);
            assert_eq!(r.pop(), Some(Hold(1, 9)));
            assert!(!r.pending());
        }
    }

    #[test]
    fn stock_interruption_exceptions_and_timeline_bypass_are_distinct() {
        for code in [0xe0, 0xe7, 0x1fe1, 256, 7935, 17450, 17459] {
            let mut r = configured([4, 5, 6, 7, 8]);
            r.press(SUPER, 0, 0);
            assert_eq!(r.press(code, 1, 2), code);
            assert_eq!(r.press(9, 2, 3), 9);
            assert_eq!(r.pop(), None);
        }
        for code in [17152, 17154, 53852, 53979] {
            let mut r = configured([4, 5, 6, 7, 8]);
            r.press(SUPER, 0, 0);
            assert_eq!(r.press(code, 1, 2), code);
            assert_eq!(r.press(9, 2, 3), 0);
            assert_eq!(r.pop(), Some(Hold(0, 4)));
        }
        for code in [17492, 17501] {
            let mut r = configured([4, 5, 6, 7, 8]);
            r.press(SUPER, 0, 0);
            assert_eq!(r.press(code, 1, 2), 0);
            assert_eq!(r.pop(), Some(Hold(0, 4)));
            r.reset();
            r.scan(3, &[3, 0, 0, 0, 0], &[0; 5]);
            assert!(!r.pending());
        }
    }

    #[test]
    fn removing_a_modifier_exposes_the_next_neighbour_on_insertion() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(SUPER, 0, 0);
        r.press(Key::LShift as u16, 1, 1);
        assert_eq!(r.press(9, 2, 2), 9);
        r.release_modifier(Key::LShift as u16);
        r.release(1, 3);
        assert_eq!(r.pop(), None);
        assert_eq!(r.press(10, 3, 4), 0);
        assert_eq!(r.pop(), Some(Hold(0, 4)));
        r.scan(5, &[5, 0, 0, 0, 0], &[13, 0, 0, 0, 0]);
        assert_eq!(r.pop(), Some(Tap(10)));
        assert!(!r.pending());
    }

    #[test]
    fn repeat_taps_keep_the_original_cache_and_reconnect_clears_it() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(Key::RShift as u16, 1, 0);
        r.press(SUPER, 0, 1);
        r.release(0, 2);
        r.release_modifier(Key::RShift as u16);
        r.release(1, 3);
        r.press(SUPER, 0, 4);
        r.release(0, 5);
        r.scan(149, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(RoleEvent::Modifiers(2)));
        assert_eq!(r.pop(), Some(Tap(7)));
        r.press(Key::LAlt as u16, 1, 150);
        r.reset();
        r.press(SUPER, 0, 151);
        r.release(0, 152);
        r.scan(296, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(4)));
    }

    #[test]
    fn releasing_one_shift_clears_the_shared_stock_cache_bit() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(Key::LShift as u16, 1, 0);
        r.press(Key::RShift as u16, 2, 1);
        r.release_modifier(Key::LShift as u16);
        r.release(1, 2);
        r.press(SUPER, 0, 3);
        r.release(0, 4);
        r.release_modifier(Key::RShift as u16);
        r.release(2, 5);
        r.scan(148, &[0; 5], &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(4)));
    }

    #[test]
    fn active_rows_stop_at_erased_record_or_limit() {
        let mut r = configured([4, 5, 1, 1, 1]);
        assert_eq!(r.press(SUPER + 1, 0, 100), 0);
        assert!(!r.pending());
        r.set_map(&[4; 774]);
        r.configure([0; 4], [0; 5]);
        assert_eq!(r.press(SUPER + 70, 0, 200), 0);
        assert!(!r.pending());
        assert_eq!(r.press(SUPER + 69, 0, 300), 0);
        assert!(r.pending());
    }
}
