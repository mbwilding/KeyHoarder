use super::{
    super::{persistence, session_with},
    Events, Io, gestures, map_keys, request, scan,
};

const SMART: u16 = 54112;
const TAP: u16 = 54113;
const HOLD: u16 = 54114;

fn saved(actions: [u16; 5], test: impl FnOnce(&Io, &Events, &mut dyn FnMut())) {
    let (mut writer, pages) = persistence::start();
    let [tap, hold, tap_hold, double, double_hold] = actions;
    let row = format!("{tap} {hold} {tap_hold} {double} {double_hold} 1 ");
    session_with(Some(&mut writer.focus), |io, _, poll| {
        request(io, poll, &format!("superkeys.map {row}\n"));
        request(io, poll, "superkeys.timeout 20\n");
        request(io, poll, "superkeys.holdstart 10\n");
        request(io, poll, "superkeys.repeat 1\n");
        map_keys(io, poll, &[53980]);
    });
    let mut boot = persistence::reboot(writer, pages);
    session_with(Some(&mut boot), |io, events, poll| {
        assert!(request(io, poll, "superkeys.map\n").starts_with(row.as_bytes()));
        assert_eq!(request(io, poll, "superkeys.repeat\n"), b"1 ");
        test(io, events, poll);
    });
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
                scan(events, start + 10, 1);
                gestures(io, poll, &[]);
                scan(events, start + 11, 1);
                if action == SMART {
                    scan(events, start + 211, 1);
                    gestures(io, poll, &[]);
                    scan(events, start + 212, 1);
                }
                gestures(io, poll, &[(kind, value)]);
                for now in [213, 214, 300, 600, 1200] {
                    scan(events, start + now, 1);
                    gestures(io, poll, &[]);
                }
                scan(events, start + 1201, 0);
                gestures(io, poll, &[(kind, 0)]);
            });
        }
    }
}

#[test]
fn double_tap_fallback_injects_two_complete_pairs() {
    for (action, kind, value) in [(SMART, 1, 3), (TAP, 3, 1), (HOLD, 4, 2)] {
        saved([action, 5, 6, 1, 8], |io, events, poll| {
            for now in 1..=4 {
                scan(events, now, (now % 2) as u8);
            }
            scan(events, 24, 0);
            gestures(io, poll, &[]);
            scan(events, 25, 0);
            let pair = [(kind, value), (kind, 0)];
            if action == SMART {
                gestures(io, poll, &pair);
            } else {
                gestures(io, poll, &pair.repeat(2));
            }
            scan(events, 300, 0);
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
                scan(events, end + 20, 0);
                gestures(io, poll, &[]);
                scan(events, end + 21, 0);
                if action == SMART {
                    scan(events, end + 121, 0);
                    gestures(io, poll, &[]);
                    scan(events, end + 122, 0);
                    gestures(io, poll, &[(kind, value)]);
                } else {
                    gestures(io, poll, &[(kind, value), (kind, 0)]);
                }
                scan(events, end + 500, 0);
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
