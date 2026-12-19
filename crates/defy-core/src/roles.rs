pub(crate) mod aliases;
pub(crate) mod conversion;
mod timeline;
use aliases::Aliases;

use crate::{hid::Key, layout::SHIFT};

pub(crate) const SUPER: u16 = 53980;
const MODIFIER: u16 = 0xc011;
const LAYER: u16 = 0xc812;
const ACTIVE: usize = 70;
pub(crate) const CAPACITY: usize = 8;
const EVENT_CAPACITY: usize = 3 * ACTIVE + 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RoleEvent {
    Modifiers(u8),
    Tap(u16),
    TapTwice(u16),
    Hold(usize, u16),
}

#[derive(Clone, Copy)]
enum Role {
    Plain(u16),
    Dual(u16, u16),
    Super(bool),
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Edge {
    pub position: usize,
    pub time: u32,
    pub down: bool,
}

pub(crate) fn is_modifier(code: u16) -> bool {
    (code < 0x4000 && modifier_mask(code) != 0) || (SHIFT..=0x44ff).contains(&code)
}

pub(crate) struct Roles {
    map: [[u16; 5]; ACTIVE],
    aliases: Aliases,
    qu: [u16; 4],
    sk: [u16; 5],
    prior: Option<u32>,
    modifiers: u8,
    timeline: timeline::Timeline,
    head: usize,
    events: [Option<RoleEvent>; EVENT_CAPACITY],
    count: usize,
}

impl Default for Roles {
    fn default() -> Self {
        Self {
            map: [[1; 5]; ACTIVE],
            aliases: Aliases::default(),
            qu: [250, 80, 50, 75],
            sk: [500, 144, 20, 236, 80],
            prior: None,
            modifiers: 0,
            timeline: Default::default(),
            head: 0,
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

pub(crate) fn first_change(
    previous: &[u16; dygma_protocol::ROWS],
    rows: &[u16; dygma_protocol::ROWS],
) -> Option<usize> {
    let row = (0..rows.len()).find(|&i| previous[i] != rows[i])?;
    let col = first_column(previous[row] ^ rows[row]);
    Some(row * 16 + col)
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

    #[cfg(test)]
    pub(crate) fn set_map(&mut self, map: &[u16; 774]) {
        self.aliases.rebuild(map);
        self.replace_actions(map);
    }

    pub(crate) fn install_map(&mut self, map: &[u16; 774], aliases: &Aliases) {
        self.aliases = *aliases;
        self.replace_actions(map);
    }

    fn replace_actions(&mut self, map: &[u16; 774]) {
        self.timeline.cancel_gestures();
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
        self.head = 0;
        self.count = 0;
    }

    pub(crate) fn pending(&self) -> bool {
        self.count > 0 || (self.timeline.active() && self.timeline.pending())
    }

    pub(crate) fn superkey_edge(&self, code: u16) -> bool {
        self.timeline.active() || !matches!(self.role(code), Role::Plain(_))
    }

    pub(crate) fn pop(&mut self) -> Option<RoleEvent> {
        if self.count == 0 {
            return None;
        }
        let event = self.events[self.head];
        self.head = (self.head + 1) % EVENT_CAPACITY;
        self.count -= 1;
        event
    }

    fn emit(&mut self, event: RoleEvent) {
        if self.count < EVENT_CAPACITY {
            self.events[(self.head + self.count) % EVENT_CAPACITY] = Some(event);
            self.count += 1;
        }
    }

    #[cfg(feature = "host-model")]
    pub(crate) fn binding_actions(&self, code: u16) -> [u16; 5] {
        match self.role(code) {
            Role::Plain(action) => [action, 0, 0, 0, 0],
            Role::Dual(tap, hold) => [tap, hold, 0, 0, 0],
            Role::Super(_) => self.map[usize::from(code - SUPER)],
        }
    }

    fn role(&self, code: u16) -> Role {
        if let Some([tap, hold]) = self.aliases.actions(code) {
            return Role::Dual(tap, hold);
        }
        match code {
            SUPER..=54107 => {
                let Some(&actions) = self.map.get(usize::from(code - SUPER)) else {
                    return Role::Plain(0);
                };
                let [tap, hold, a, b, c] = actions;
                if actions == [1; 5] {
                    return Role::Plain(0);
                }
                let fast = tap != 1 && hold != 1 && [a, b, c] == [1; 3];
                if let Some(numeric) = conversion::encode(actions) {
                    return self
                        .aliases
                        .actions(numeric)
                        .map_or(Role::Plain(numeric), |[tap, hold]| Role::Dual(tap, hold));
                }
                Role::Super(fast)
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

    pub(crate) fn dual(&self, code: u16) -> bool {
        matches!(self.role(code), Role::Dual(_, _))
    }

    #[cfg(test)]
    fn qukey_decision(&self, queue: &[Edge], now: u32, code: u16) -> Option<u16> {
        self.decide(queue, now, code, true).map(|(first, _)| first)
    }

    pub(crate) fn decide(
        &self,
        queue: &[Edge],
        now: u32,
        code: u16,
        reporting: bool,
    ) -> Option<(u16, Option<u16>)> {
        let Role::Dual(primary, alternate) = self.role(code) else {
            return Some((code, None));
        };
        let head = queue.first()?;
        let recent = !is_modifier(primary) && self.recent(now);
        // Qukeys.cpp keeps the original address and mapping after the prior interval flush.
        let remaining = &queue[usize::from(recent)..];
        let decision = self.resolve(
            remaining,
            now,
            head.position,
            [primary, alternate],
            reporting,
        );
        if recent {
            Some((primary, decision))
        } else {
            decision.map(|code| (code, None))
        }
    }

    fn resolve(
        &self,
        queue: &[Edge],
        now: u32,
        position: usize,
        [primary, alternate]: [u16; 2],
        reporting: bool,
    ) -> Option<u16> {
        let (head, rest) = queue.split_first()?;
        let space_cadet = is_modifier(primary);
        let elapsed = now.wrapping_sub(head.time) as u16;
        let mut next = None;
        for (index, edge) in rest.iter().enumerate() {
            if edge.down {
                if space_cadet {
                    return Some(primary);
                }
                next.get_or_insert(edge.time);
            } else if edge.position == position {
                if let Some(start) = next
                    && self.qu[1] != 0
                {
                    // Stock promotes the two 16 bit timestamps before subtracting.
                    let overlap = u32::from(edge.time as u16).wrapping_sub(u32::from(start as u16));
                    let timeout = (overlap.wrapping_mul(100) / u32::from(self.qu[1])) as u16;
                    if now.wrapping_sub(start) as u16 <= timeout {
                        continue;
                    }
                }
                return Some(if space_cadet { alternate } else { primary });
            } else if elapsed > self.qu[2]
                && rest[..index]
                    .iter()
                    .any(|other| other.position == edge.position)
            {
                return Some(alternate);
            }
        }
        if queue.len() == CAPACITY {
            Some(primary)
        } else if reporting && elapsed > self.qu[0] {
            Some(if space_cadet { primary } else { alternate })
        } else {
            None
        }
    }

    #[cfg(test)]
    fn press(&mut self, code: u16, position: usize, now: u32) -> u16 {
        self.press_at(code, position, now, now)
    }

    pub(crate) fn press_at(&mut self, code: u16, position: usize, now: u32, original: u32) -> u16 {
        if !self.timeline.active() && code < Key::LCtrl as u16 {
            self.record(code, original);
            return code;
        }
        let key = match self.role(code) {
            Role::Super(fast) => {
                self.start_super(code, position, now, fast);
                return 0;
            }
            Role::Plain(key) | Role::Dual(key, _) => key,
        };
        self.modifiers |= modifier_mask(key);
        self.record(key, original);
        if self.timeline.active() {
            self.follow(key, position, now)
        } else {
            key
        }
    }

    pub(crate) fn release_modifier(&mut self, code: u16) {
        self.modifiers &= !modifier_mask(code);
    }

    pub(crate) fn release(&mut self, position: usize, now: u32) {
        if self.timeline.active() {
            self.release_entry(position, now);
        }
    }

    #[cfg(test)]
    fn scan(
        &mut self,
        now: u32,
        rows: &[u16; dygma_protocol::ROWS],
        previous: &[u16; dygma_protocol::ROWS],
    ) {
        self.scan_mapped(now, rows, || first_change(previous, rows), |_| 0);
    }

    pub(crate) fn scan_mapped(
        &mut self,
        now: u32,
        rows: &[u16; dygma_protocol::ROWS],
        first: impl FnOnce() -> Option<usize>,
        lookup: impl FnOnce(usize) -> u16,
    ) {
        if self.timeline.active() {
            let mut release = None;
            if let Some(pos) = first() {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoleEvent::{Hold, Tap};

    fn configured(actions: [u16; 5]) -> Roles {
        let mut roles = Roles::default();
        let mut map = [u16::MAX; 774];
        map[..5].copy_from_slice(&actions);
        roles.set_map(&map);
        roles
    }

    fn down(position: usize, time: u32) -> Edge {
        Edge {
            position,
            time,
            down: true,
        }
    }

    fn up(position: usize, time: u32) -> Edge {
        Edge {
            position,
            time,
            down: false,
        }
    }

    #[test]
    fn modifier_releases_include_flagged_keys_and_layer_shifts() {
        for code in [Key::LCtrl as u16, 0x3fe7, SHIFT, SHIFT + 42] {
            assert!(is_modifier(code));
        }
        for code in [Key::A as u16, 0x40e1, 0x80e1, SHIFT - 1, SUPER] {
            assert!(!is_modifier(code));
        }
    }

    #[test]
    fn queued_prior_key_uses_its_original_time_and_current_reporting_pass() {
        let mut r = Roles::default();
        r.press_at(Key::A as u16, 1, 170, 100);
        let code = MODIFIER + 0x604;
        let queue = [down(0, 110)];
        assert_eq!(r.qukey_decision(&queue, 175, code), Some(Key::A as u16));
        assert_eq!(r.qukey_decision(&queue, 176, code), None);
        assert_eq!(r.qukey_decision(&queue, 360, code), None);
        assert_eq!(r.qukey_decision(&queue, 361, code), Some(Key::RAlt as u16));
        assert_eq!(
            r.qukey_decision(&[queue[0], up(0, 190)], 190, code),
            Some(Key::A as u16)
        );
    }

    #[test]
    fn rollover_and_short_chord_use_the_first_subsequent_press() {
        let mut r = configured([4, 0xe1, 1, 1, 1]);
        assert!(r.dual(SUPER));
        let queue = [
            down(0, 100),
            up(7, 105),
            down(1, 180),
            down(2, 200),
            up(0, 220),
            up(1, 225),
        ];
        assert_eq!(r.qukey_decision(&queue[..5], 230, SUPER), None);
        assert_eq!(
            r.qukey_decision(&queue[..5], 231, SUPER),
            Some(Key::A as u16)
        );
        assert_eq!(
            r.qukey_decision(&queue, 225, SUPER),
            Some(Key::LShift as u16)
        );
        assert_eq!(r.qukey_decision(&queue, 231, SUPER), Some(Key::A as u16));
        r.qu[1] = 0;
        assert_eq!(r.qukey_decision(&queue, 225, SUPER), Some(Key::A as u16));
    }

    #[test]
    fn earlier_chord_beats_a_later_release_of_the_dual_use_key() {
        let r = Roles::default();
        let queue = [down(0, 0), down(2, 10), up(2, 20), up(0, 80)];
        let code = MODIFIER + 4;
        assert_eq!(r.qukey_decision(&queue[..3], 50, code), None);
        assert_eq!(
            r.qukey_decision(&queue[..3], 51, code),
            Some(Key::LCtrl as u16)
        );
        assert_eq!(r.qukey_decision(&queue, 200, code), Some(Key::LCtrl as u16));
    }

    #[test]
    fn eighth_edge_checks_chord_before_forcing_primary() {
        let r = Roles::default();
        let mut queue = core::array::from_fn::<_, CAPACITY, _>(|pos| down(pos, 10));
        queue[0] = down(0, 0);
        let code = MODIFIER + 4;
        assert_eq!(r.qukey_decision(&queue[..7], 51, code), None);
        assert_eq!(r.qukey_decision(&queue, 251, code), Some(Key::A as u16));
        queue[7] = up(1, 50);
        assert_eq!(r.qukey_decision(&queue, 50, code), Some(Key::A as u16));
        assert_eq!(r.qukey_decision(&queue, 51, code), Some(Key::LCtrl as u16));
    }

    #[test]
    fn queued_releases_count_towards_the_eight_edge_limit() {
        let r = Roles::default();
        let code = MODIFIER + 4;
        let queue = [
            down(0, 0),
            down(1, 10),
            up(1, 11),
            down(2, 12),
            up(2, 13),
            down(3, 14),
            up(3, 15),
            down(4, 16),
        ];
        assert_eq!(r.qukey_decision(&queue[..7], 16, code), None);
        assert_eq!(r.qukey_decision(&queue, 16, code), Some(Key::A as u16));
    }

    #[test]
    fn layer_holds_and_rollover_use_wrapping_timestamps() {
        let mut r = Roles::default();
        let code = LAYER + 0x204;
        let queue = [down(7, u32::MAX - 100), down(3, 10)];
        assert_eq!(r.qukey_decision(&queue, 149, code), None);
        assert_eq!(r.qukey_decision(&queue, 150, code), Some(SHIFT + 2));
        let queue = [down(0, 65500), down(1, 65530), up(0, 65550)];
        assert_eq!(r.qukey_decision(&queue, 65556, code), None);
        assert_eq!(r.qukey_decision(&queue, 65751, code), Some(SHIFT + 2));
        r.qu[0] = u16::MAX;
        assert_eq!(r.qukey_decision(&queue, 65530 + 62284, code), None);
        assert_eq!(
            r.qukey_decision(&queue, 65530 + 62285, code),
            Some(Key::A as u16)
        );
    }

    #[test]
    fn burst_events_drain_in_order_across_ring_wrap_and_reset() {
        let mut r = Roles::default();
        for i in 0..EVENT_CAPACITY {
            r.emit(Hold(i, 4));
        }
        for i in 0..EVENT_CAPACITY {
            assert_eq!(r.pop(), Some(Hold(i, 4)));
            r.emit(Hold(i, 5));
        }
        for i in 0..EVENT_CAPACITY {
            assert_eq!(r.pop(), Some(Hold(i, 5)));
        }
        assert_eq!(r.pop(), None);
        r.emit(Tap(4));
        r.reset();
        assert_eq!(r.pop(), None);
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
        assert_eq!(r.pop(), Some(RoleEvent::TapTwice(4)));
        r.scan(109, &[16, 0, 0, 0, 0], &[0; 5]);
        assert_eq!(r.pop(), Some(Hold(4, 9)));
        r.press(SUPER, 2, 150);
        r.reset();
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
