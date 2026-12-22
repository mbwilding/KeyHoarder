//! One tap-hold engine. A key bound to an [`Entry`] of up to five actions is decided from its
//! own presses and releases and the keys typed around it, and everything comes out in the order
//! it was typed. Keys with a single action pass straight through.
//!
//! This is not wired into [`crate::keyboard`] yet; see the merged engine steps in `PLAN.md`.

/// An empty action in an [`Entry`].
pub const NONE: u16 = 1;

/// The actions of one key: tap, hold, tap then hold, double tap, double tap then hold.
pub type Entry = [u16; 5];

const QUEUE: usize = 24;

fn none(code: u16) -> bool {
    matches!(code, 0 | NONE | u16::MAX)
}

fn typing(code: u16) -> bool {
    matches!(code, 4..=0x27 | 0x2d..=0x38)
}

fn modifier(code: u16) -> bool {
    matches!(code, 0xe0..=0xe7)
}

/// Whether an entry needs deciding at all.
pub fn gesture(entry: &Entry) -> bool {
    entry[1..].iter().any(|&code| !none(code))
}

fn multi(entry: &Entry) -> bool {
    entry[2..].iter().any(|&code| !none(code))
}

/// Times in milliseconds, and the overlap as a percentage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TapHold {
    /// A key held this long takes its hold action.
    pub hold_ms: u16,
    /// A second press this soon after a tap continues the gesture.
    pub double_tap_ms: u16,
    /// When the key is released during another key's press, the share of that press the two
    /// must overlap for the hold action. Zero never holds on a rollover.
    pub overlap_percent: u8,
    /// Another key pressed and released while this one is down makes a hold only after this.
    pub minimum_hold_ms: u8,
    /// A key pressed this soon after typing a letter is always a tap.
    pub typing_protection_ms: u8,
}

impl TapHold {
    pub const DEFAULT: Self = Self {
        hold_ms: 236,
        double_tap_ms: 144,
        overlap_percent: 80,
        minimum_hold_ms: 50,
        typing_protection_ms: 75,
    };
}
impl Default for TapHold {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Out {
    /// The key at a position went down as `code` and stays down until its release.
    Press {
        position: u8,
        code: u16,
    },
    Release {
        position: u8,
    },
    /// A press and release of `code`, twice over when a double tap has no action of its own.
    Tap {
        position: u8,
        code: u16,
        twice: bool,
    },
}

#[derive(Clone, Copy)]
enum Kind {
    /// A press, with its entry once it has reached the front of the queue.
    Down(Option<Entry>),
    Up,
}

#[derive(Clone, Copy)]
struct Edge {
    position: u8,
    time: u32,
    kind: Kind,
}

enum Decision {
    Wait,
    /// A tap of `code` that used the key's edges up to and including index `last`.
    Tap {
        code: u16,
        twice: bool,
        last: usize,
    },
    /// A hold of `code` that began with the press at index `down`.
    Hold {
        code: u16,
        down: usize,
    },
}

pub struct Gestures {
    pub timing: TapHold,
    queue: [Edge; QUEUE],
    len: usize,
    typed: Option<u32>,
    force: bool,
}

impl Default for Gestures {
    fn default() -> Self {
        Self {
            timing: TapHold::default(),
            queue: [Edge {
                position: 0,
                time: 0,
                kind: Kind::Up,
            }; QUEUE],
            len: 0,
            typed: None,
            force: false,
        }
    }
}

impl Gestures {
    /// Whether any key is still waiting for its decision.
    pub fn pending(&self) -> bool {
        self.len != 0
    }

    pub fn reset(&mut self) {
        self.len = 0;
        self.typed = None;
        self.force = false;
    }

    /// Records a key that was pressed without going through the queue.
    pub fn typed(&mut self, code: u16, now: u32) {
        if typing(code) {
            self.typed = Some(now);
        }
    }

    /// Queues a key going down. Returns false when there was no room: take everything
    /// [`Self::next`] offers, then press again.
    pub fn press(&mut self, position: u8, now: u32) -> bool {
        self.push(Edge {
            position,
            time: now,
            kind: Kind::Down(None),
        })
    }

    /// Queues a key coming up, with the same contract as [`Self::press`].
    pub fn release(&mut self, position: u8, now: u32) -> bool {
        self.push(Edge {
            position,
            time: now,
            kind: Kind::Up,
        })
    }

    fn push(&mut self, edge: Edge) -> bool {
        if self.len == QUEUE {
            // Out of room: the oldest key stops waiting and becomes its tap action, held.
            self.force = true;
            return false;
        }
        self.queue[self.len] = edge;
        self.len += 1;
        true
    }

    fn remove(&mut self, index: usize) {
        self.queue.copy_within(index + 1..self.len, index);
        self.len -= 1;
    }

    /// The next thing that is settled as of `now`, in the order typed. Call it until it gives
    /// nothing after every edge and on every scan. `lookup` gives the entry of the key at a
    /// position; it is asked when that key's press reaches the front, so a layer that an
    /// earlier hold has just switched to already applies.
    pub fn next(&mut self, now: u32, mut lookup: impl FnMut(u8) -> Entry) -> Option<Out> {
        while self.len != 0 {
            let head = self.queue[0];
            let position = head.position;
            let entry = match head.kind {
                Kind::Up => {
                    self.remove(0);
                    return Some(Out::Release { position });
                }
                Kind::Down(Some(entry)) => entry,
                Kind::Down(None) => {
                    let entry = lookup(position);
                    let recent = self.typed.is_some_and(|time| {
                        head.time.wrapping_sub(time) <= u32::from(self.timing.typing_protection_ms)
                    });
                    let entry = if gesture(&entry) && recent && !modifier(entry[0]) {
                        [entry[0], NONE, NONE, NONE, NONE]
                    } else {
                        entry
                    };
                    self.queue[0].kind = Kind::Down(Some(entry));
                    entry
                }
            };
            let forced = core::mem::take(&mut self.force);
            if !gesture(&entry) || forced {
                self.remove(0);
                if typing(entry[0]) {
                    self.typed = Some(head.time);
                }
                return Some(Out::Press {
                    position,
                    code: entry[0],
                });
            }
            match self.decide(&entry, now) {
                Decision::Wait => return None,
                Decision::Tap { code, twice, last } => {
                    if typing(code) {
                        self.typed = Some(head.time);
                    }
                    self.drop_key(position, last);
                    if !none(code) {
                        return Some(Out::Tap {
                            position,
                            code,
                            twice,
                        });
                    }
                }
                Decision::Hold { code, down } => {
                    self.drop_key(position, down);
                    if !none(code) {
                        return Some(Out::Press { position, code });
                    }
                }
            }
        }
        None
    }

    /// Removes the edges of one key up to and including index `last`.
    fn drop_key(&mut self, position: u8, last: usize) {
        for index in (0..=last).rev() {
            if self.queue[index].position == position {
                self.remove(index);
            }
        }
    }

    fn find(&self, from: usize, test: impl Fn(&Edge) -> bool) -> Option<usize> {
        (from..self.len).find(|&i| test(&self.queue[i]))
    }

    /// Decides the gesture whose first press is at the head of the queue.
    fn decide(&self, entry: &Entry, now: u32) -> Decision {
        let t = self.timing;
        let key = self.queue[0].position;
        let or = |code: u16, fallback: u16| if none(code) { fallback } else { code };
        let mut taps = 0;
        let mut down = 0;
        loop {
            let pressed = self.queue[down].time;
            let hold = Decision::Hold {
                code: if taps == 0 {
                    or(entry[1], entry[0])
                } else {
                    or(entry[2], entry[0])
                },
                down,
            };
            let up = self.find(down + 1, |e| {
                e.position == key && matches!(e.kind, Kind::Up)
            });
            let end = up.unwrap_or(self.len);
            let released = up.map_or(now, |i| self.queue[i].time);
            if released.wrapping_sub(pressed) >= u32::from(t.hold_ms) {
                return hold;
            }
            let other_down = |e: &Edge| e.position != key && matches!(e.kind, Kind::Down(_));
            // The first other key pressed after this one.
            let other = self.find(down + 1, other_down);
            // A key pressed and released inside this key's press.
            for j in down + 1..end {
                let edge = self.queue[j];
                if !other_down(&edge) {
                    continue;
                }
                let lifted = self.find(j + 1, |e| {
                    e.position == edge.position && matches!(e.kind, Kind::Up)
                });
                if let Some(k) = lifted.filter(|&k| k < end)
                    && self.queue[k].time.wrapping_sub(pressed) >= u32::from(t.minimum_hold_ms)
                {
                    return hold;
                }
            }
            // This key went up while a later key was still down: a rollover, held only on
            // enough overlap.
            if up.is_some() && t.overlap_percent != 0 {
                let lift = |j: usize| {
                    let position = self.queue[j].position;
                    self.find(j + 1, |e| {
                        e.position == position && matches!(e.kind, Kind::Up)
                    })
                };
                let still = (down + 1..end)
                    .find(|&j| other_down(&self.queue[j]) && lift(j).is_none_or(|k| k > end));
                if let Some(j) = still {
                    let other_up = lift(j);
                    let from = self.queue[j].time;
                    let shared = released.wrapping_sub(from);
                    let whole = other_up
                        .map_or(now, |k| self.queue[k].time)
                        .wrapping_sub(from);
                    let enough = shared.saturating_mul(100)
                        >= whole.saturating_mul(u32::from(t.overlap_percent));
                    match other_up {
                        Some(_) if enough => return hold,
                        None if enough => return Decision::Wait,
                        _ => {}
                    }
                }
            }
            let Some(up) = up else {
                return Decision::Wait;
            };
            taps += 1;
            if taps == 2 {
                let double = Decision::Tap {
                    code: or(entry[3], entry[0]),
                    twice: none(entry[3]),
                    last: up,
                };
                if none(entry[4]) || other.is_some() {
                    return double;
                }
                // A third press that stays down is the double tap then hold action.
                return match self.find(up + 1, |e| matches!(e.kind, Kind::Down(_))) {
                    Some(i)
                        if self.queue[i].position == key
                            && self.queue[i].time.wrapping_sub(released)
                                <= u32::from(t.double_tap_ms) =>
                    {
                        let lifted =
                            self.find(i + 1, |e| e.position == key && matches!(e.kind, Kind::Up));
                        let held = now.wrapping_sub(self.queue[i].time);
                        if lifted.is_some() {
                            double
                        } else if held >= u32::from(t.hold_ms) {
                            Decision::Hold {
                                code: entry[4],
                                down: i,
                            }
                        } else {
                            Decision::Wait
                        }
                    }
                    Some(_) => double,
                    None if now.wrapping_sub(released) > u32::from(t.double_tap_ms) => double,
                    None => Decision::Wait,
                };
            }
            let tap = Decision::Tap {
                code: entry[0],
                twice: false,
                last: up,
            };
            if !multi(entry) || other.is_some() {
                return tap;
            }
            match self.find(up + 1, |e| matches!(e.kind, Kind::Down(_))) {
                Some(i)
                    if self.queue[i].position == key
                        && self.queue[i].time.wrapping_sub(released)
                            <= u32::from(t.double_tap_ms) =>
                {
                    down = i;
                }
                Some(_) => return tap,
                None if now.wrapping_sub(released) > u32::from(t.double_tap_ms) => return tap,
                None => return Decision::Wait,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    const A: u16 = 4;
    const B: u16 = 5;
    const C: u16 = 6;
    const SHIFT: u16 = 0xe1;
    const CTRL: u16 = 0xe0;
    const PLAIN_B: Entry = [B, NONE, NONE, NONE, NONE];
    const TAP_HOLD: Entry = [A, SHIFT, NONE, NONE, NONE];
    const FULL: Entry = [A, SHIFT, CTRL, C, 0xe2];

    struct Bench {
        g: Gestures,
        map: [Entry; 64],
        out: Vec<Out>,
    }

    impl Default for Bench {
        fn default() -> Self {
            Self {
                g: Gestures::default(),
                map: [[0, NONE, NONE, NONE, NONE]; 64],
                out: Vec::new(),
            }
        }
    }

    impl Bench {
        fn down(&mut self, position: u8, now: u32, entry: Entry) -> &mut Self {
            self.map[usize::from(position)] = entry;
            if !self.g.press(position, now) {
                self.at(now);
                assert!(self.g.press(position, now));
            }
            self.at(now)
        }

        fn up(&mut self, position: u8, now: u32) -> &mut Self {
            if !self.g.release(position, now) {
                self.at(now);
                assert!(self.g.release(position, now));
            }
            self.at(now)
        }

        fn at(&mut self, now: u32) -> &mut Self {
            let map = &self.map;
            while let Some(out) = self.g.next(now, |p| map[usize::from(p)]) {
                self.out.push(out);
            }
            self
        }

        fn take(&mut self) -> Vec<Out> {
            core::mem::take(&mut self.out)
        }
    }

    fn press(position: u8, code: u16) -> Out {
        Out::Press { position, code }
    }

    fn release(position: u8) -> Out {
        Out::Release { position }
    }

    fn tap(position: u8, code: u16) -> Out {
        Out::Tap {
            position,
            code,
            twice: false,
        }
    }

    #[test]
    fn plain_keys_pass_straight_through() {
        let mut b = Bench::default();
        b.down(1, 0, PLAIN_B).up(1, 30);
        assert_eq!(b.take(), [press(1, B), release(1)]);
        assert!(!b.g.pending());
    }

    #[test]
    fn a_short_press_is_a_tap_and_a_long_one_a_hold() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD);
        assert!(b.take().is_empty() && b.g.pending());
        b.up(0, 100);
        assert_eq!(b.take(), [tap(0, A)]);

        b.down(0, 1000, TAP_HOLD).at(1235);
        assert!(b.take().is_empty());
        b.at(1236);
        assert_eq!(b.take(), [press(0, SHIFT)]);
        b.up(0, 1300);
        assert_eq!(b.take(), [release(0)]);
    }

    #[test]
    fn a_key_typed_inside_the_press_makes_a_hold_and_keeps_its_place() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD).down(1, 60, PLAIN_B);
        assert!(b.take().is_empty(), "the later key waits for the decision");
        b.up(1, 90);
        assert_eq!(b.take(), [press(0, SHIFT), press(1, B), release(1)]);
        b.up(0, 120);
        assert_eq!(b.take(), [release(0)]);
    }

    #[test]
    fn a_nested_press_shorter_than_the_minimum_hold_waits_for_the_release() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD).down(1, 10, PLAIN_B).up(1, 40);
        assert!(b.take().is_empty());
        b.up(0, 45);
        assert_eq!(b.take(), [tap(0, A), press(1, B), release(1)]);
    }

    #[test]
    fn a_rollover_is_a_tap_unless_the_presses_mostly_overlap() {
        // Released 20 ms into a 100 ms press of the next key: typing, so a tap.
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD).down(1, 80, PLAIN_B).up(0, 100);
        assert!(
            b.take().is_empty(),
            "the next key could still come up in time"
        );
        b.at(106);
        assert_eq!(b.take(), [tap(0, A), press(1, B)]);
        b.up(1, 180);
        assert_eq!(b.take(), [release(1)]);

        // Released 90 ms into a 100 ms press: held on purpose.
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD)
            .down(1, 10, PLAIN_B)
            .up(0, 100)
            .up(1, 110);
        assert_eq!(
            b.take(),
            [press(0, SHIFT), press(1, B), release(0), release(1)]
        );

        // With no overlap setting a rollover is always a tap, at once.
        let mut b = Bench::default();
        b.g.timing.overlap_percent = 0;
        b.down(0, 0, TAP_HOLD).down(1, 10, PLAIN_B).up(0, 100);
        assert_eq!(b.take(), [tap(0, A), press(1, B)]);
    }

    #[test]
    fn a_key_soon_after_typing_is_always_a_tap() {
        let mut b = Bench::default();
        b.down(1, 0, PLAIN_B).up(1, 20).down(0, 60, TAP_HOLD);
        assert_eq!(b.take(), [press(1, B), release(1), press(0, A)]);
        b.at(600).up(0, 700);
        assert_eq!(b.take(), [release(0)]);

        // After a pause the same key can hold again, and a modifier tap never counts as typing.
        b.down(0, 1000, TAP_HOLD).at(1300);
        assert_eq!(b.take(), [press(0, SHIFT)]);
    }

    #[test]
    fn five_actions_follow_taps_and_holds() {
        let window = u32::from(TapHold::default().double_tap_ms);
        // Tap: waits out the window, because a second press could follow.
        let mut b = Bench::default();
        b.down(0, 0, FULL).up(0, 50).at(50 + window);
        assert!(b.take().is_empty());
        b.at(51 + window);
        assert_eq!(b.take(), [tap(0, A)]);

        // Hold.
        b.down(0, 1000, FULL).at(1236).up(0, 1300);
        assert_eq!(b.take(), [press(0, SHIFT), release(0)]);

        // Tap then hold.
        b.down(0, 2000, FULL)
            .up(0, 2050)
            .down(0, 2100, FULL)
            .at(2336);
        assert_eq!(b.take(), [press(0, CTRL)]);
        b.up(0, 2400);
        assert_eq!(b.take(), [release(0)]);

        // Double tap: waits out the window, because a third press could be held.
        b.down(0, 3000, FULL)
            .up(0, 3050)
            .down(0, 3100, FULL)
            .up(0, 3150);
        assert!(b.take().is_empty());
        b.at(3151 + window);
        assert_eq!(b.take(), [tap(0, C)]);
        assert!(!b.g.pending());
    }

    #[test]
    fn a_double_tap_without_its_own_action_taps_twice() {
        let mut b = Bench::default();
        let entry = [A, SHIFT, CTRL, NONE, NONE];
        b.down(0, 0, entry).up(0, 40).down(0, 90, entry).up(0, 130);
        assert_eq!(
            b.take(),
            [Out::Tap {
                position: 0,
                code: A,
                twice: true
            }]
        );
    }

    #[test]
    fn another_key_ends_the_wait_for_a_second_tap() {
        let mut b = Bench::default();
        b.down(0, 0, FULL).up(0, 40).down(1, 300, PLAIN_B);
        assert_eq!(b.take(), [tap(0, A), press(1, B)]);

        // A second press after the window starts a new gesture.
        let mut b = Bench::default();
        b.down(0, 0, FULL).up(0, 40).down(0, 400, FULL);
        assert_eq!(b.take(), [tap(0, A)]);
        b.at(636);
        assert_eq!(b.take(), [press(0, SHIFT)]);
    }

    #[test]
    fn a_missing_hold_action_holds_the_tap_key() {
        let mut b = Bench::default();
        let entry = [A, NONE, NONE, C, NONE];
        b.down(0, 0, entry).at(236);
        assert_eq!(b.take(), [press(0, A)]);
        b.up(0, 500);
        assert_eq!(b.take(), [release(0)]);
    }

    #[test]
    fn two_undecided_keys_resolve_in_the_order_pressed() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD)
            .down(2, 20, [C, CTRL, NONE, NONE, NONE]);
        b.down(1, 40, PLAIN_B).up(1, 60);
        assert_eq!(
            b.take(),
            [press(0, SHIFT)],
            "the second key is still deciding"
        );
        // Its own nested press reaches the minimum hold 50 ms after its own press.
        b.down(3, 65, PLAIN_B).up(3, 75);
        assert_eq!(
            b.take(),
            [
                press(2, CTRL),
                press(1, B),
                release(1),
                press(3, B),
                release(3)
            ]
        );
        b.up(2, 80).up(0, 90);
        assert_eq!(b.take(), [release(2), release(0)]);
    }

    #[test]
    fn a_full_queue_settles_the_oldest_key_as_its_tap() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD);
        for i in 1..=QUEUE as u8 {
            b.down(i, u32::from(i), PLAIN_B);
        }
        let out = b.take();
        assert_eq!(out[0], press(0, A));
        assert_eq!(out.len(), QUEUE + 1);
        assert!(!b.g.pending());
    }

    #[test]
    fn a_key_is_looked_up_when_it_reaches_the_front() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD).down(1, 60, PLAIN_B);
        // The hold switches layer before the waiting key is looked up.
        b.map[1] = [C, NONE, NONE, NONE, NONE];
        b.up(1, 90);
        assert_eq!(b.take(), [press(0, SHIFT), press(1, C), release(1)]);
    }

    #[test]
    fn a_blocked_key_still_reports_its_press() {
        let mut b = Bench::default();
        b.down(1, 0, [0, NONE, NONE, NONE, NONE]).up(1, 10);
        assert_eq!(b.take(), [press(1, 0), release(1)]);
    }

    #[test]
    fn a_third_press_held_is_the_double_tap_then_hold_action() {
        const FIVE: Entry = [A, SHIFT, B, C, 0xe0];
        let mut b = Bench::default();
        b.down(0, 0, FIVE).up(0, 10).down(0, 20, FIVE).up(0, 30);
        assert!(b.take().is_empty(), "a third press may follow");
        b.down(0, 40, FIVE).at(275);
        assert!(b.take().is_empty());
        b.at(276).up(0, 300);
        assert_eq!(b.take(), [press(0, 0xe0), release(0)]);

        b.down(0, 1000, FIVE)
            .up(0, 1010)
            .down(0, 1020, FIVE)
            .up(0, 1030);
        b.at(1174);
        assert!(b.take().is_empty());
        b.at(1175);
        assert_eq!(b.take(), [tap(0, C)]);
    }

    #[test]
    fn times_wrap() {
        let mut b = Bench::default();
        let start = u32::MAX - 100;
        b.down(0, start, TAP_HOLD).at(start.wrapping_add(236));
        assert_eq!(b.take(), [press(0, SHIFT)]);
    }

    #[test]
    fn reset_forgets_everything() {
        let mut b = Bench::default();
        b.down(0, 0, TAP_HOLD).down(1, 5, PLAIN_B).up(1, 6);
        b.g.reset();
        b.at(1000);
        assert!(b.take().is_empty() && !b.g.pending());
        // Releases always pass through, pressed or not.
        b.up(0, 1001);
        assert_eq!(b.take(), [release(0)]);
    }
}
