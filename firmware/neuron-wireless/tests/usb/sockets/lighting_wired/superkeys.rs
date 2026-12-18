use super::{
    HAS_KEYS, Half, Io, LEFT, Port, RIGHT, UP, master, request, startup_both, typing, with_halves,
};
use defy_core::hid::Key;

const DOWN: &[u8] = &[1, 0, 0, 0, 0];
const P: u8 = 1 << (Key::P as u8 % 8);
const Q: u8 = 1 << (Key::Q as u8 % 8);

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

fn paired_down(halves: &[Half; 2], poll: &mut dyn FnMut(), left: usize) {
    for half in halves {
        assert!(half.request.replace(Some(vec![2, 1])).is_none());
    }
    poll();
    for hand in [LEFT, RIGHT] {
        let half = &halves[hand.index()];
        assert_eq!(*half.armed.borrow(), [2, 0x80]);
        let mut keys = [1, 0, 0, 0, 0];
        if hand == LEFT {
            keys[0] <<= left;
        }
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
                    paired_down(halves, poll, left);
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
