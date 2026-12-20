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
pub struct Timing {
    /// A key held this long takes its hold action.
    pub hold: u16,
    /// A second press this soon after a tap continues the gesture.
    pub tap_window: u16,
    /// When the key is released during another key's press, the share of that press the two
    /// must overlap for the hold action. Zero never holds on a rollover.
    pub overlap: u8,
    /// Another key pressed and released while this one is down makes a hold only after this.
    pub min_hold: u16,
    /// A key pressed this soon after typing a letter is always a tap.
    pub prior: u16,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            hold: 236,
            tap_window: 144,
            overlap: 80,
            min_hold: 50,
            prior: 75,
        }
    }
}

/// How a key chooses between its tap and hold actions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    /// By time: held past the hold time, or overlapping another key enough.
    #[default]
    Timed,
    /// No timing: hold as soon as another key is pressed while it is down, otherwise tap.
    Press,
    /// No timing: hold when another key is pressed and released while it is down, so rolling
    /// off it onto the next key while typing stays a tap.
    Chord,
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
    Down(Entry, Mode),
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
    pub timing: Timing,
    queue: [Edge; QUEUE],
    len: usize,
    down: u128,
    typed: Option<u32>,
}

impl Default for Gestures {
    fn default() -> Self {
        Self {
            timing: Timing::default(),
            queue: [Edge {
                position: 0,
                time: 0,
                kind: Kind::Up,
            }; QUEUE],
            len: 0,
            down: 0,
            typed: None,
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
        self.down = 0;
        self.typed = None;
    }

    pub fn press(
        &mut self,
        position: u8,
        now: u32,
        entry: Entry,
        mode: Mode,
        out: &mut impl FnMut(Out),
    ) {
        let recent = mode == Mode::Timed
            && self
                .typed
                .is_some_and(|time| now.wrapping_sub(time) <= u32::from(self.timing.prior));
        let entry = if gesture(&entry) && recent && !modifier(entry[0]) && !self.waiting(position) {
            [entry[0], NONE, NONE, NONE, NONE]
        } else {
            entry
        };
        if !gesture(&entry) && typing(entry[0]) {
            self.typed = Some(now);
        }
        self.push(
            Edge {
                position,
                time: now,
                kind: Kind::Down(entry, mode),
            },
            now,
            out,
        );
    }

    pub fn release(&mut self, position: u8, now: u32, out: &mut impl FnMut(Out)) {
        self.push(
            Edge {
                position,
                time: now,
                kind: Kind::Up,
            },
            now,
            out,
        );
    }

    /// Decides whatever the passing of time settles. Call it on every scan.
    pub fn tick(&mut self, now: u32, out: &mut impl FnMut(Out)) {
        while self.len != 0 && self.step(now, out) {}
    }

    /// Whether the key at a position has a gesture in the queue that a new press continues.
    fn waiting(&self, position: u8) -> bool {
        self.queue[..self.len].iter().any(|e| {
            e.position == position && matches!(e.kind, Kind::Down(entry, _) if gesture(&entry))
        })
    }

    fn push(&mut self, edge: Edge, now: u32, out: &mut impl FnMut(Out)) {
        if self.len == QUEUE {
            // Out of room: the oldest key stops waiting and becomes its tap action, held.
            if let Kind::Down(entry, _) = &mut self.queue[0].kind {
                *entry = [entry[0], NONE, NONE, NONE, NONE];
            }
            self.tick(now, out);
        }
        if self.len < QUEUE {
            self.queue[self.len] = edge;
            self.len += 1;
        }
        self.tick(now, out);
    }

    fn remove(&mut self, index: usize) {
        self.queue.copy_within(index + 1..self.len, index);
        self.len -= 1;
    }

    /// Handles the edge at the head of the queue. Returns whether it made progress.
    fn step(&mut self, now: u32, out: &mut impl FnMut(Out)) -> bool {
        let head = self.queue[0];
        let bit = 1u128 << (head.position & 127);
        let (entry, mode) = match head.kind {
            Kind::Up => {
                self.remove(0);
                if self.down & bit != 0 {
                    self.down &= !bit;
                    out(Out::Release {
                        position: head.position,
                    });
                }
                return true;
            }
            Kind::Down(entry, mode) => (entry, mode),
        };
        if !gesture(&entry) {
            self.remove(0);
            if !none(entry[0]) {
                self.down |= bit;
                out(Out::Press {
                    position: head.position,
                    code: entry[0],
                });
            }
            return true;
        }
        match self.decide(&entry, mode, now) {
            Decision::Wait => false,
            Decision::Tap { code, twice, last } => {
                if typing(code) {
                    self.typed = Some(head.time);
                }
                self.drop_key(head.position, last);
                if !none(code) {
                    out(Out::Tap {
                        position: head.position,
                        code,
                        twice,
                    });
                }
                true
            }
            Decision::Hold { code, down } => {
                self.drop_key(head.position, down);
                if !none(code) {
                    self.down |= bit;
                    out(Out::Press {
                        position: head.position,
                        code,
                    });
                }
                true
            }
        }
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
    fn decide(&self, entry: &Entry, mode: Mode, now: u32) -> Decision {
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
            if mode == Mode::Timed && released.wrapping_sub(pressed) >= u32::from(t.hold) {
                return hold;
            }
            let other_down = |e: &Edge| e.position != key && matches!(e.kind, Kind::Down(_, _));
            // The first other key pressed after this one.
            let other = self.find(down + 1, other_down);
            let inside = other.filter(|&j| j < end);
            if mode == Mode::Press && inside.is_some() {
                return hold;
            }
            // A key pressed and released inside this key's press: a chord.
            let least = if mode == Mode::Timed { t.min_hold } else { 0 };
            for j in down + 1..end {
                let edge = self.queue[j];
                if !other_down(&edge) {
                    continue;
                }
                let lifted = self.find(j + 1, |e| {
                    e.position == edge.position && matches!(e.kind, Kind::Up)
                });
                if let Some(k) = lifted.filter(|&k| k < end)
                    && self.queue[k].time.wrapping_sub(pressed) >= u32::from(least)
                {
                    return hold;
                }
            }
            // This key went up while a later key was still down: a rollover, held only on
            // enough overlap.
            if up.is_some() && mode == Mode::Timed && t.overlap != 0 {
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
                    let enough =
                        shared.saturating_mul(100) >= whole.saturating_mul(u32::from(t.overlap));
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
                return Decision::Tap {
                    code: or(entry[3], entry[0]),
                    twice: none(entry[3]),
                    last: up,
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
            match self.find(up + 1, |e| matches!(e.kind, Kind::Down(_, _))) {
                Some(i)
                    if self.queue[i].position == key
                        && self.queue[i].time.wrapping_sub(released) <= u32::from(t.tap_window) =>
                {
                    down = i;
                }
                Some(_) => return tap,
                None if now.wrapping_sub(released) > u32::from(t.tap_window) => return tap,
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

    #[derive(Default)]
    struct Bench {
        g: Gestures,
        out: Vec<Out>,
    }

    impl Bench {
        fn down(&mut self, position: u8, now: u32, entry: Entry) -> &mut Self {
            self.mode(position, now, entry, Mode::Timed)
        }

        fn mode(&mut self, position: u8, now: u32, entry: Entry, mode: Mode) -> &mut Self {
            let out = &mut self.out;
            self.g
                .press(position, now, entry, mode, &mut |o| out.push(o));
            self
        }

        fn up(&mut self, position: u8, now: u32) -> &mut Self {
            let out = &mut self.out;
            self.g.release(position, now, &mut |o| out.push(o));
            self
        }

        fn at(&mut self, now: u32) -> &mut Self {
            let out = &mut self.out;
            self.g.tick(now, &mut |o| out.push(o));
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
    fn a_chord_shorter_than_the_minimum_hold_waits_for_the_release() {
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
        b.g.timing.overlap = 0;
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
        let window = u32::from(Timing::default().tap_window);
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

        // Double tap, decided on the second release.
        b.down(0, 3000, FULL)
            .up(0, 3050)
            .down(0, 3100, FULL)
            .up(0, 3150);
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
        // Its own chord reaches the minimum hold 50 ms after its own press.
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
    fn press_mode_holds_on_any_other_key_and_never_by_time() {
        let mut b = Bench::default();
        b.mode(0, 0, TAP_HOLD, Mode::Press).at(5000);
        assert!(b.take().is_empty(), "no hold by time");
        b.up(0, 6000);
        assert_eq!(b.take(), [tap(0, A)]);

        b.mode(0, 7000, TAP_HOLD, Mode::Press)
            .down(1, 7001, PLAIN_B);
        assert_eq!(b.take(), [press(0, SHIFT), press(1, B)]);
        b.up(0, 7002).up(1, 7003);
        assert_eq!(b.take(), [release(0), release(1)]);

        // Typing just before does not force a tap in this mode.
        b.down(1, 8000, PLAIN_B).up(1, 8010);
        b.mode(0, 8020, TAP_HOLD, Mode::Press)
            .down(1, 8030, PLAIN_B);
        assert_eq!(
            b.take(),
            [press(1, B), release(1), press(0, SHIFT), press(1, B)]
        );
    }

    #[test]
    fn chord_mode_holds_only_when_the_other_key_is_released_inside() {
        let mut b = Bench::default();
        b.mode(0, 0, TAP_HOLD, Mode::Chord)
            .down(1, 1, PLAIN_B)
            .at(5000);
        assert!(b.take().is_empty());
        b.up(1, 5001);
        assert_eq!(b.take(), [press(0, SHIFT), press(1, B), release(1)]);
        b.up(0, 5002);
        assert_eq!(b.take(), [release(0)]);

        // Rolling off onto the next key is a tap, however long either was down.
        b.mode(0, 6000, TAP_HOLD, Mode::Chord)
            .down(1, 6900, PLAIN_B)
            .up(0, 6950);
        assert_eq!(b.take(), [tap(0, A), press(1, B)]);
        b.up(1, 7000);
        assert_eq!(b.take(), [release(1)]);

        // Alone it is a tap at any length.
        b.mode(0, 8000, TAP_HOLD, Mode::Chord).up(0, 9999);
        assert_eq!(b.take(), [tap(0, A)]);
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
        b.down(0, 0, TAP_HOLD).down(1, 5, PLAIN_B);
        b.g.reset();
        b.at(1000).up(0, 1001).up(1, 1002);
        assert!(b.take().is_empty() && !b.g.pending());
    }
}
