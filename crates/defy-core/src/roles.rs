const SUPER: u16 = 53980;
const MODIFIER: u16 = 0xc011;
const LAYER: u16 = 0xc812;
const ACTIVE: usize = 70;
const CAPACITY: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RoleEvent {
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
    Super([u16; 5], bool),
}

#[derive(Clone, Copy, Default)]
struct Press {
    code: u16,
    position: usize,
    start: u32,
    timestamp: u32,
    released: bool,
    superkey: bool,
    taps: u8,
    modifier: u16,
}

pub(crate) struct Roles {
    map: [[u16; 5]; ACTIVE],
    qu: [u16; 4],
    sk: [u16; 5],
    prior: Option<u32>,
    queue: [Press; CAPACITY],
    length: usize,
    events: [Option<RoleEvent>; CAPACITY * 2],
    count: usize,
}

impl Default for Roles {
    fn default() -> Self {
        Self {
            map: [[1; 5]; ACTIVE],
            qu: [250, 80, 50, 75],
            sk: [500, 144, 20, 236, 80],
            prior: None,
            queue: [Press::default(); CAPACITY],
            length: 0,
            events: [None; CAPACITY * 2],
            count: 0,
        }
    }
}

fn layer(code: u16) -> bool {
    matches!(code, 17450..=17459 | 17492..=17501)
}

fn interrupts(code: u16) -> bool {
    !layer(code) && !matches!(code, 0xe0..=0xe7 | 256..=7935 | 17152..=17154 | 53852..=53979)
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
        self.length = 0;
        self.count = 0;
    }

    pub(crate) fn pending(&self) -> bool {
        self.length > 0 || self.count > 0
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
                    Role::Super(actions, fast)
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
        self.tick(now);
        let role = self.role(code);
        if self.length > 0 {
            let last = &mut self.queue[self.length - 1];
            if last.position == position
                && last.code == code
                && last.released
                && matches!(role, Role::Super(_, false))
            {
                last.taps = last.taps.saturating_add(1);
                last.released = false;
                last.start = now;
                last.timestamp = now;
                return 0;
            }
            if matches!(self.role(self.queue[0].code), Role::Super(..)) {
                if !interrupts(code) {
                    return code;
                }
                self.resolve(now, true);
            }
        }
        if self.length == 0 {
            match role {
                Role::Plain(key) => {
                    self.record(key, now);
                    return key;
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
            superkey: matches!(role, Role::Super(..)),
            ..Press::default()
        };
        self.length += 1;
        self.tick(now);
        0
    }

    pub(crate) fn release(&mut self, position: usize, now: u32) {
        if let Some(key) = self.queue[..self.length]
            .iter_mut()
            .find(|k| k.position == position && !k.released)
        {
            key.released = true;
            if !key.superkey {
                key.timestamp = now;
            }
        }
        self.tick(now);
    }

    pub(crate) fn scan(&mut self, now: u32, rows: &[u16; defy_protocol::ROWS]) {
        if self.length == 0 {
            return;
        }
        for key in &mut self.queue[..self.length] {
            if key.superkey {
                // Stock refreshes the tap clock on down scans before checking timeouts.
                if rows[key.position / 16] & (1 << (key.position % 16)) != 0 {
                    key.timestamp = now;
                } else {
                    key.released = true;
                }
            }
        }
        self.tick(now);
    }

    fn tick(&mut self, now: u32) {
        while self.length > 0 && self.resolve(now, self.length == CAPACITY) {}
    }

    fn resolve(&mut self, now: u32, force: bool) -> bool {
        let key = self.queue[0];
        let elapsed = now.wrapping_sub(key.start);
        let rest = &self.queue[1..self.length];
        let mut tap = key.released;
        let mut twice = false;
        let mut relook = false;
        let mut modifier = 0;
        let code = match self.role(key.code) {
            Role::Plain(code) => code,
            Role::Super(actions, fast) => {
                if force || !rest.is_empty() {
                    tap = true;
                } else if key.released {
                    if !fast && now.wrapping_sub(key.timestamp) <= u32::from(self.sk[1]) {
                        return false;
                    }
                } else if elapsed <= u32::from(self.sk[3]) {
                    return false;
                }
                match (tap, key.taps) {
                    (true, 0) => actions[0],
                    (false, 0) => actions[1],
                    (false, 1) => actions[2],
                    (false, 2) => actions[4],
                    _ if actions[3] == 1 => {
                        twice = true;
                        actions[0]
                    }
                    _ => actions[3],
                }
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
                if force || self.recent(key.start) || (tap && !delayed) {
                    primary
                } else if chord || elapsed > u32::from(self.qu[0]) {
                    relook = !tap && layer(hold);
                    modifier = hold;
                    hold
                } else {
                    return false;
                }
            }
        };
        self.length -= 1;
        self.queue.copy_within(1..=self.length, 0);
        self.record(code, key.start);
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
                if twice {
                    self.emit(RoleEvent::Tap(code));
                }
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
                r.scan(i * 50 + 17, &[128, 0, 0, 0, 0]);
                r.release(7, i * 50 + 20);
            }
            let deadline = if hold {
                r.press(SUPER, 7, taps * 50);
                taps * 50 + 236
            } else {
                (taps - 1) * 50 + 17 + 144
            };
            r.tick(deadline);
            assert_eq!(r.pop(), None);
            r.tick(deadline + 1);
            assert_eq!(r.pop(), Some(event));
            r.release(7, deadline + 2);
            assert!(!r.pending());
        }
    }

    #[test]
    fn release_scan_precedes_hold_resolution_even_after_a_gap() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(SUPER, 31, 0);
        r.scan(236, &[0, 0x8000, 0, 0, 0]);
        r.scan(237, &[0; 5]);
        r.release(31, 237);
        r.scan(380, &[0; 5]);
        assert_eq!(r.pop(), None);
        r.scan(381, &[0; 5]);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert!(!r.pending());

        r.press(SUPER, 31, 500);
        r.scan(800, &[0; 5]);
        r.release(31, 800);
        assert_eq!(r.pop(), Some(Tap(4)));
        assert!(!r.pending());
    }

    #[test]
    fn repeat_press_on_expiry_scan_refreshes_the_tap_clock_across_wrap() {
        let mut r = configured([4, 5, 6, 7, 8]);
        r.press(SUPER, 0, u32::MAX - 105);
        r.scan(u32::MAX - 100, &[1, 0, 0, 0, 0]);
        r.scan(u32::MAX - 99, &[0; 5]);
        r.release(0, u32::MAX - 99);
        r.scan(43, &[0; 5]);
        r.scan(44, &[1, 0, 0, 0, 0]);
        r.press(SUPER, 0, 44);
        r.scan(46, &[0; 5]);
        r.release(0, 46);
        r.scan(188, &[0; 5]);
        assert_eq!(r.pop(), None);
        r.scan(189, &[0; 5]);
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
        assert_eq!(r.pop(), Some(Tap(4)));
        assert_eq!(r.pop(), Some(Tap(4)));
        r.press(SUPER, 2, 150);
        r.reset();
        r.tick(400);
        assert!(!r.pending());
        assert_eq!(r.press(SUPER, 2, 402), 0);
        assert!(r.pending());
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
