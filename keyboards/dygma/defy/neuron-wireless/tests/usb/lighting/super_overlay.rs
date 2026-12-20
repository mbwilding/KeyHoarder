use super::{Events, Io, gestures, map_keys, request, scan, session};

const SMART: u16 = 54112;
const TAP: u16 = 54113;
const HOLD: u16 = 54114;

fn saved(actions: [u16; 5], test: impl FnOnce(&Io, &Events, &mut dyn FnMut())) {
    let [tap, hold, tap_hold, double, double_hold] = actions;
    let row = format!("{tap} {hold} {tap_hold} {double} {double_hold} 1 ");
    session(|io, events, poll| {
        request(io, poll, &format!("superkeys.map {row}\n"));
        request(io, poll, "superkeys.timeout 20\n");
        request(io, poll, "superkeys.holdstart 10\n");
        request(io, poll, "superkeys.repeat 1\n");
        map_keys(io, poll, &[53980]);
        assert!(request(io, poll, "superkeys.map\n").starts_with(row.as_bytes()));
        test(io, events, poll);
    });
}

/// Scans every millisecond so that a test does not depend on the exact decision time.
fn run(events: &Events, from: u32, to: u32, bits: u8) {
    for now in from..=to {
        scan(events, now, bits);
    }
}

#[test]
fn held_actions_do_not_repeat_and_release_with_the_physical_binding() {
    for slot in [1, 2, 4] {
        for (action, kind, value) in [(SMART, 1, 2), (TAP, 3, 1), (HOLD, 4, 2)] {
            let mut actions = [4, 5, 6, 7, 8];
            actions[slot] = action;
            saved(actions, |io, events, poll| {
                let start = match slot {
                    1 => 1,
                    2 => 3,
                    _ => 5,
                };
                for now in 1..=start {
                    scan(events, now, (now % 2) as u8);
                }
                run(events, start + 1, start + 8, 1);
                gestures(io, poll, &[]);
                run(events, start + 10, start + 300, 1);
                gestures(io, poll, &[(kind, value)]);
                run(events, start + 301, start + 1200, 1);
                gestures(io, poll, &[]);
                scan(events, start + 1201, 0);
                gestures(io, poll, &[(kind, 0)]);
            });
        }
    }
}

#[test]
fn a_double_tap_without_its_own_action_taps_twice() {
    for (action, kind, value) in [(SMART, 1, 3), (TAP, 3, 1), (HOLD, 4, 2)] {
        saved([action, 5, 6, 1, 8], |io, events, poll| {
            for now in 1..=4 {
                scan(events, now, (now % 2) as u8);
            }
            run(events, 5, 300, 0);
            let pair = [(kind, value), (kind, 0)];
            if action == SMART {
                gestures(io, poll, &pair);
            } else {
                gestures(io, poll, &pair.repeat(2));
            }
            run(events, 301, 600, 0);
            gestures(io, poll, &[]);
        });
    }
}

#[test]
fn timed_out_taps_close_overlay_actions_without_another_physical_release() {
    for slot in [0, 3] {
        for (action, kind, value) in [(SMART, 1, 1), (TAP, 3, 1), (HOLD, 4, 2)] {
            let mut actions = [4, 5, 6, 7, 8];
            actions[slot] = action;
            saved(actions, |io, events, poll| {
                let end = if slot == 0 { 2 } else { 4 };
                for now in 1..=end {
                    scan(events, now, (now % 2) as u8);
                }
                run(events, end + 1, end + 19, 0);
                gestures(io, poll, &[]);
                run(events, end + 20, end + 300, 0);
                if action == SMART {
                    gestures(io, poll, &[(kind, value)]);
                } else {
                    gestures(io, poll, &[(kind, value), (kind, 0)]);
                }
                run(events, end + 301, end + 600, 0);
                gestures(io, poll, &[]);
            });
        }
    }
}

#[test]
fn fast_and_late_taps_remain_balanced_after_a_second_press() {
    for (code, kind, value) in [(SMART, 1, 1), (TAP, 3, 1), (HOLD, 4, 2)] {
        for fast in [true, false] {
            let third = if fast { 1 } else { 6 };
            saved([code, 5, third, 1, 1], |io, events, poll| {
                for start in [1, 501] {
                    let timeout = start + if fast { 1 } else { 22 };
                    scan(events, start, 1);
                    scan(events, start + 1, 0);
                    if !fast {
                        gestures(io, poll, &[]);
                        scan(events, timeout, 0);
                    }
                    if code == SMART {
                        gestures(io, poll, &[]);
                        scan(events, timeout + 101, 0);
                        gestures(io, poll, &[(kind, value)]);
                    } else {
                        gestures(io, poll, &[(kind, value), (kind, 0)]);
                    }
                    scan(events, timeout + 201, 0);
                    gestures(io, poll, &[]);
                }
            });
        }
    }
}
