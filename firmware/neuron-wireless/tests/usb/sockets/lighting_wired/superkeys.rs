use super::{
    HAS_KEYS, Half, Io, LEFT, Port, RIGHT, UP, master, request, startup_both, typing, with_halves,
};
use defy_core::hid::Key;

const DOWN: &[u8] = &[1, 0, 0, 0, 0];
const P_BINDING: [u8; 5] = [4, 0, 0, 0, 0];
const P: u8 = 1 << (Key::P as u8 % 8);
const Q: u8 = 1 << (Key::Q as u8 % 8);
const R: u8 = 1 << (Key::R as u8 % 8);
const S: u8 = 1 << (Key::S as u8 % 8);

fn bind(io: &Io, poll: &mut dyn FnMut(), superkey: Port, left: usize) {
    let mut map = [0; 16];
    let (sk, letter) = if superkey == LEFT {
        (left, 15)
    } else {
        (15, left)
    };
    map[sk] = 53980;
    map[letter] = Key::Q as u16;
    request(io, poll, "superkeys.map 19 21 22 23 24 1\n");
    crate::lighting::map_keys(io, poll, &map);
}

fn paired_keys(halves: &[Half; 2], poll: &mut dyn FnMut(), left: u8, right: u8) {
    for half in halves {
        assert!(half.request.replace(Some(vec![2, 1])).is_none());
    }
    poll();
    for (hand, bits) in [(LEFT, left), (RIGHT, right)] {
        let half = &halves[hand.index()];
        assert_eq!(*half.armed.borrow(), [2, 0x80]);
        let keys = [bits, 0, 0, 0, 0];
        let frame = typing::frame(hand, HAS_KEYS, &[&keys]);
        assert!(half.request.replace(Some(frame)).is_none());
    }
    poll();
    for half in halves {
        assert!(half.request.take().is_none());
        assert_eq!(*half.armed.borrow(), [2, 0x80]);
    }
}

#[test]
fn simultaneous_frames_follow_physical_scan_order_on_either_socket() {
    for (sk, letter) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for left in 0..=1 {
            for seed_sk_first in [true, false] {
                with_halves(|io, bridge, halves, ms, poll| {
                    startup_both(halves, poll);
                    bind(io, poll, sk, left);
                    let sk_first = (sk == LEFT) == (left == 0);
                    let last = if seed_sk_first { letter } else { sk };
                    master(halves, last, poll).send(HAS_KEYS, UP);
                    paired_keys(halves, poll, 1 << left, 1);
                    typing::reports(io, poll, &[(0, if sk_first { P } else { Q })]);
                    ms.set(1);
                    bridge.tick(ms.get(), [true; 2]);
                    if sk_first {
                        typing::reports(io, poll, &[(0, P | Q)]);
                    } else {
                        typing::reports(io, poll, &[]);
                    }
                    master(halves, letter, poll).send(HAS_KEYS, UP);
                    typing::reports(io, poll, &[(0, if sk_first { P } else { 0 })]);
                    master(halves, sk, poll).send(HAS_KEYS, UP);
                    ms.set(146);
                    bridge.tick(ms.get(), [true; 2]);
                    if sk_first {
                        typing::reports(io, poll, &[(0, 0)]);
                    } else {
                        typing::reports(io, poll, &[(0, P), (0, 0)]);
                    }
                });
            }
        }
    }
}

#[test]
fn rapid_opposite_hand_tap_survives_two_slots_in_one_frame() {
    for (sk, letter) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for held in [true, false] {
            with_halves(|io, bridge, halves, ms, poll| {
                startup_both(halves, poll);
                bind(io, poll, sk, 0);
                master(halves, sk, poll).send(HAS_KEYS, DOWN);
                if !held {
                    master(halves, sk, poll).send(HAS_KEYS, UP);
                }
                typing::reports(io, poll, &[]);
                master(halves, letter, poll).send_slots(HAS_KEYS, &[DOWN, UP]);
                if held {
                    typing::reports(io, poll, &[(0, P), (0, P | Q), (0, P)]);
                    master(halves, sk, poll).send(HAS_KEYS, UP);
                    typing::reports(io, poll, &[(0, 0)]);
                } else {
                    typing::reports(io, poll, &[(0, P), (0, 0), (0, Q), (0, 0)]);
                }
                ms.set(250);
                bridge.tick(ms.get(), [true; 2]);
                typing::reports(io, poll, &[]);
            });
        }
    }
}

#[test]
fn equal_superkey_deadlines_finish_on_separate_scans_in_press_order() {
    for (first, second) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for release in [[first, second], [second, first]] {
            with_halves(|io, bridge, halves, ms, poll| {
                startup_both(halves, poll);
                let mut map = [0; 16];
                let (p, q) = if first == LEFT { (0, 15) } else { (15, 0) };
                map[p] = 53980;
                map[q] = 53984;
                let actions = format!("19 21 22 23 24 1 {}20 21 22 23 24 1", "1 ".repeat(18));
                request(io, poll, &format!("superkeys.map {actions}\n"));
                crate::lighting::map_keys(io, poll, &map);
                for hand in [first, second] {
                    master(halves, hand, poll).send(HAS_KEYS, DOWN);
                }
                for hand in release {
                    master(halves, hand, poll).send(HAS_KEYS, UP);
                }
                for (now, usage) in [(144, None), (145, Some(P)), (146, Some(Q)), (147, None)] {
                    ms.set(now);
                    bridge.tick(now, [true; 2]);
                    if let Some(bits) = usage {
                        typing::reports(io, poll, &[(0, bits), (0, 0)]);
                    } else {
                        typing::reports(io, poll, &[]);
                    }
                }
            });
        }
    }
}

fn prepare_interruption(
    io: &Io,
    halves: &[Half; 2],
    poll: &mut dyn FnMut(),
    release_first: bool,
    seed: Port,
) -> u8 {
    startup_both(halves, poll);
    let shift = usize::from(!release_first);
    let letter = 1 - shift;
    let mut map = [0; 16];
    map[2] = 53980;
    map[shift] = Key::LShift as u16;
    map[letter] = Key::R as u16;
    map[15] = Key::Q as u16;
    request(io, poll, "superkeys.map 19 21 22 23 24 1\n");
    crate::lighting::map_keys(io, poll, &map);

    let with_shift = [P_BINDING[0] | (1 << shift), 0, 0, 0, 0];
    master(halves, LEFT, poll).send(HAS_KEYS, &P_BINDING);
    master(halves, LEFT, poll).send(HAS_KEYS, &with_shift);
    master(halves, seed, poll).send(HAS_KEYS, if seed == LEFT { &with_shift } else { UP });
    typing::reports(io, poll, &[(2, 0)]);
    P_BINDING[0] | (1 << letter)
}

#[test]
fn paired_letter_presses_and_shift_release_follow_scan_order() {
    for release_first in [false, true] {
        for seed in [LEFT, RIGHT] {
            with_halves(|io, bridge, halves, ms, poll| {
                let left = prepare_interruption(io, halves, poll, release_first, seed);

                paired_keys(halves, poll, left, 1);
                if release_first {
                    typing::reports(io, poll, &[(0, 0), (0, P)]);
                } else {
                    typing::reports(io, poll, &[(2, R), (2, R | Q)]);
                }
                let tick = |now| {
                    ms.set(now);
                    bridge.tick(now, [true; 2]);
                };
                tick(1);
                if release_first {
                    typing::reports(io, poll, &[(0, P | Q | R)]);
                } else {
                    typing::reports(io, poll, &[]);
                }
                tick(2);
                if release_first {
                    typing::reports(io, poll, &[]);
                } else {
                    typing::reports(io, poll, &[(0, Q | R)]);
                }
                let held = if release_first { P } else { 0 };
                master(halves, RIGHT, poll).send(HAS_KEYS, UP);
                master(halves, LEFT, poll).send(HAS_KEYS, &P_BINDING);
                typing::reports(io, poll, &[(0, held | R), (0, held)]);
                master(halves, LEFT, poll).send(HAS_KEYS, UP);
                tick(146);
                if release_first {
                    typing::reports(io, poll, &[(0, 0)]);
                } else {
                    typing::reports(io, poll, &[]);
                }
                tick(147);
                if release_first {
                    typing::reports(io, poll, &[]);
                } else {
                    typing::reports(io, poll, &[(0, P), (0, 0)]);
                }
            });
        }
    }
}

fn poll_both(halves: &[Half; 2], poll: &mut dyn FnMut()) {
    for half in halves {
        assert!(half.request.replace(Some(super::POLL.to_vec())).is_none());
    }
    poll();
    for half in halves {
        assert!(half.request.take().is_none());
        assert_eq!(*half.armed.borrow(), [2, 0x82]);
    }
}

#[test]
fn mixed_interruptions_drain_at_the_host_hid_poll_interval() {
    const HID_IN: u8 = 0x83;
    for release_first in [false, true] {
        for seed in [LEFT, RIGHT] {
            for missed in [0, 3] {
                with_halves(|io, bridge, halves, ms, poll| {
                    let left = prepare_interruption(io, halves, poll, release_first, seed);
                    io.limit_in(HID_IN, 1);
                    let reports: &[(u32, u8, u8)] = if release_first {
                        &[
                            (missed, 0, 0),
                            (missed + 1, 0, P),
                            (missed + 2, 0, P | Q | R),
                            (missed + 3, 0, P | R),
                            (missed + 4, 0, P),
                            (missed + 5, 0, 0),
                        ]
                    } else {
                        &[
                            (missed, 2, R),
                            (missed + 1, 2, Q | R),
                            (missed + 2, 0, Q | R),
                            (missed + 3, 0, R),
                            (missed + 4, 0, 0),
                            (147, 0, P),
                            (148, 0, 0),
                        ]
                    };
                    let mut reports = reports.iter().peekable();
                    for frame in 0..=149 {
                        ms.set(frame);
                        bridge.tick(frame, [true; 2]);
                        match frame {
                            0 => paired_keys(halves, poll, left, 1),
                            2 => {
                                master(halves, RIGHT, poll).send(HAS_KEYS, UP);
                                master(halves, LEFT, poll).send_slots(HAS_KEYS, &[&P_BINDING, UP]);
                            }
                            _ => poll_both(halves, poll),
                        }
                        if frame < missed {
                            continue;
                        }
                        if let Some(&(_, modifier, bits)) =
                            reports.next_if(|entry| entry.0 == frame)
                        {
                            typing::reports(io, poll, &[(modifier, bits)]);
                        } else {
                            typing::reports(io, poll, &[]);
                        }
                    }
                    assert!(reports.next().is_none());
                    typing::reports(io, poll, &[]);
                });
            }
        }
    }
}

fn press_duplicate(
    io: &Io,
    halves: &[Half; 2],
    poll: &mut dyn FnMut(),
    hands: [Port; 2],
    actions: &str,
) {
    startup_both(halves, poll);
    request(io, poll, &format!("superkeys.map {actions}\n"));
    let mut map = [0; 16];
    map[0] = 53980;
    map[15] = 53980;
    crate::lighting::map_keys(io, poll, &map);
    for hand in hands {
        master(halves, hand, poll).send(HAS_KEYS, DOWN);
    }
    typing::reports(io, poll, &[]);
}

#[test]
fn duplicate_superkey_uses_one_tap_count_and_the_last_release_deadline() {
    for (first, second) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for [released, survivor] in [[first, second], [second, first]] {
            with_halves(|io, bridge, halves, ms, poll| {
                press_duplicate(io, halves, poll, [first, second], "19 20 22 21 23 1");
                master(halves, released, poll).send(HAS_KEYS, UP);
                ms.set(145);
                bridge.tick(ms.get(), [true; 2]);
                typing::reports(io, poll, &[]);
                master(halves, survivor, poll).send(HAS_KEYS, UP);
                ms.set(289);
                bridge.tick(ms.get(), [true; 2]);
                typing::reports(io, poll, &[]);
                ms.set(290);
                bridge.tick(ms.get(), [true; 2]);
                typing::reports(io, poll, &[(0, R), (0, 0)]);
            });
        }
    }
}

#[test]
fn duplicate_fast_superkey_rearms_at_the_second_position() {
    for (first, second) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for [released, survivor] in [[first, second], [second, first]] {
            with_halves(|io, bridge, halves, ms, poll| {
                press_duplicate(io, halves, poll, [first, second], "19 20 1 1 1 1");
                master(halves, released, poll).send(HAS_KEYS, UP);
                if survivor == second {
                    typing::reports(io, poll, &[(0, P)]);
                } else {
                    typing::reports(io, poll, &[(0, P), (0, 0)]);
                }
                master(halves, survivor, poll).send(HAS_KEYS, UP);
                ms.set(250);
                bridge.tick(ms.get(), [true; 2]);
                if survivor == second {
                    typing::reports(io, poll, &[(0, 0)]);
                } else {
                    typing::reports(io, poll, &[]);
                }
            });
        }
    }
}

const LEFT_SHIFTS: u8 = 0b0011_1110;
const RIGHT_SHIFTS: u8 = 0b0000_1111;
const EXTRA: u8 = 1 << 4;
const EXTRA_DOWN: &[u8] = &[RIGHT_SHIFTS | EXTRA, 0, 0, 0, 0];
const EXTRA_UP: &[u8] = &[RIGHT_SHIFTS, 0, 0, 0, 0];
const EXTRA_ALONE: &[u8] = &[EXTRA, 0, 0, 0, 0];

fn fill_timeline(io: &Io, halves: &[Half; 2], poll: &mut dyn FnMut(), extra: u16, actions: &str) {
    startup_both(halves, poll);
    request(
        io,
        poll,
        &format!("superkeys.map 19 21 22 23 24 1 {actions}\n"),
    );
    request(io, poll, "superkeys.holdstart 10\n");
    let mut map = [0; 16];
    map[0] = 53980;
    map[1..6].fill(Key::LShift as u16);
    map[12..16].fill(Key::LShift as u16);
    map[11] = extra;
    crate::lighting::map_keys(io, poll, &map);

    let mut left = 1u8;
    let mut right = 0u8;
    master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
    for bit in 1..=5 {
        left |= 1 << bit;
        master(halves, LEFT, poll).send(HAS_KEYS, &[left, 0, 0, 0, 0]);
    }
    for bit in 0..4 {
        right |= 1 << bit;
        master(halves, RIGHT, poll).send(HAS_KEYS, &[right, 0, 0, 0, 0]);
    }
    typing::reports(io, poll, &[(2, 0)]);
}

fn drain_timeline(halves: &[Half; 2], poll: &mut dyn FnMut()) {
    let mut left = LEFT_SHIFTS | 1;
    let mut right = RIGHT_SHIFTS;
    for bit in (0..4).rev() {
        right &= !(1 << bit);
        master(halves, RIGHT, poll).send(HAS_KEYS, &[right, 0, 0, 0, 0]);
    }
    for bit in (1..=5).rev() {
        left &= !(1 << bit);
        master(halves, LEFT, poll).send(HAS_KEYS, &[left, 0, 0, 0, 0]);
    }
    master(halves, LEFT, poll).send(HAS_KEYS, UP);
}

#[test]
fn saturated_superkey_timeline_keeps_ordinary_typing_on_the_other_hand() {
    with_halves(|io, bridge, halves, ms, poll| {
        fill_timeline(io, halves, poll, Key::Q as u16, "1 1 1 1 1 1");
        master(halves, RIGHT, poll).send(HAS_KEYS, EXTRA_DOWN);
        master(halves, RIGHT, poll).send(HAS_KEYS, EXTRA_UP);
        typing::reports(io, poll, &[(2, Q), (2, 0)]);
        drain_timeline(halves, poll);
        typing::reports(io, poll, &[(0, 0)]);
        ms.set(145);
        bridge.tick(ms.get(), [true; 2]);
        typing::reports(io, poll, &[(0, P), (0, 0)]);
        master(halves, LEFT, poll).send_slots(HAS_KEYS, &[DOWN, UP]);
        ms.set(290);
        bridge.tick(ms.get(), [true; 2]);
        typing::reports(io, poll, &[(0, P), (0, 0)]);
    });
}

#[test]
fn overflow_superkey_holds_or_releases_fast_before_the_older_tap() {
    for fast in [false, true] {
        for held in [false, true] {
            with_halves(|io, bridge, halves, ms, poll| {
                let actions = if fast {
                    "20 21 1 1 1 1"
                } else {
                    "20 21 22 23 24 1"
                };
                fill_timeline(io, halves, poll, 53981, actions);
                master(halves, LEFT, poll).send(HAS_KEYS, &[LEFT_SHIFTS, 0, 0, 0, 0]);
                master(halves, RIGHT, poll).send(HAS_KEYS, EXTRA_DOWN);
                let tick = |now| {
                    ms.set(now);
                    bridge.tick(now, [true; 2]);
                };
                tick(10);
                typing::reports(io, poll, &[]);
                if held {
                    tick(11);
                    typing::reports(io, poll, &[(2, R)]);
                }
                master(halves, RIGHT, poll).send(HAS_KEYS, EXTRA_UP);
                match (held, fast) {
                    (true, _) => typing::reports(io, poll, &[(2, 0)]),
                    (false, true) => typing::reports(io, poll, &[(2, Q), (2, 0)]),
                    (false, false) => typing::reports(io, poll, &[]),
                }
                master(halves, RIGHT, poll).send(HAS_KEYS, UP);
                master(halves, LEFT, poll).send(HAS_KEYS, UP);
                typing::reports(io, poll, &[(0, 0)]);
                tick(145);
                typing::reports(io, poll, &[(0, P), (0, 0)]);
                tick(160);
                typing::reports(io, poll, &[]);
                if !fast && !held {
                    master(halves, RIGHT, poll).send(HAS_KEYS, EXTRA_ALONE);
                    tick(171);
                    typing::reports(io, poll, &[(2, 0), (2, S)]);
                    master(halves, RIGHT, poll).send(HAS_KEYS, UP);
                    typing::reports(io, poll, &[(2, 0), (0, 0)]);
                }
                master(halves, RIGHT, poll).send_slots(HAS_KEYS, &[EXTRA_ALONE, UP]);
                if !fast {
                    typing::reports(io, poll, &[]);
                    tick(ms.get() + 145);
                }
                typing::reports(io, poll, &[(0, Q), (0, 0)]);
            });
        }
    }
}

#[test]
fn full_qukey_queue_drains_paired_shift_releases_before_superkey_tap() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        request(io, poll, "superkeys.map 19 21 22 23 24 1\n");
        let mut map = [0; 16];
        map[4] = 53980;
        map[..4].fill(Key::LShift as u16);
        map[12..].fill(Key::LShift as u16);
        crate::lighting::map_keys(io, poll, &map);

        master(halves, LEFT, poll).send(HAS_KEYS, &[16, 0, 0, 0, 0]);
        paired_keys(halves, poll, 31, 15);
        typing::reports(io, poll, &[(2, 0)]);
        paired_keys(halves, poll, 16, 0);
        typing::reports(io, poll, &[]);
        for now in 1..=8 {
            ms.set(now);
            bridge.tick(now, [true; 2]);
        }
        typing::reports(io, poll, &[(0, 0)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        ms.set(152);
        bridge.tick(ms.get(), [true; 2]);
        typing::reports(io, poll, &[]);
        ms.set(153);
        bridge.tick(ms.get(), [true; 2]);
        typing::reports(io, poll, &[(0, P), (0, 0)]);
    });
}

#[test]
fn dual_use_queue_bypasses_only_an_unrelated_nonmodifier_release() {
    for key in [Key::Q, Key::LShift] {
        with_halves(|io, bridge, halves, ms, poll| {
            startup_both(halves, poll);
            let mut map = [0; 16];
            map[0] = 53980;
            map[15] = key as u16;
            request(io, poll, "superkeys.map 19 224 1 1 1 1\n");
            crate::lighting::map_keys(io, poll, &map);
            master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
            let held = if key == Key::Q { (0, Q) } else { (2, 0) };
            typing::reports(io, poll, &[held]);
            ms.set(100);
            bridge.tick(100, [true; 2]);
            paired_keys(halves, poll, 1, 0);
            let bypass = key == Key::Q;
            typing::reports(io, poll, if bypass { &[(0, 0)] } else { &[] });
            ms.set(350);
            bridge.tick(350, [true; 2]);
            typing::reports(io, poll, &[]);
            ms.set(351);
            bridge.tick(351, [true; 2]);
            typing::reports(io, poll, &[(held.0 | 1, 0)]);
            for now in 352..=353 {
                ms.set(now);
                bridge.tick(now, [true; 2]);
                typing::reports(
                    io,
                    poll,
                    if !bypass && now == 353 {
                        &[(1, 0)]
                    } else {
                        &[]
                    },
                );
            }
            master(halves, LEFT, poll).send(HAS_KEYS, UP);
            typing::reports(io, poll, &[]);
            ms.set(354);
            bridge.tick(354, [true; 2]);
            typing::reports(io, poll, &[(0, 0)]);
        });
    }
}
