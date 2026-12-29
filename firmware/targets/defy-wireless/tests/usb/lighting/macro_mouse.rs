use super::{Events, Io, Key, keyboard_reports, map_keys, request, scan, session};
use crate::commands::{QUERY, incoming, replace_macros};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const SHIFT: u8 = 2;
const TAP_HOLD: u8 = 1;
const BUTTON: u8 = 4;
const TRIGGER: u8 = 8;

enum Report {
    Keys(u8, u8),
    Mouse(u8),
    Media([u8; 4]),
}
use Report::*;

fn reports(io: &Io, poll: &mut dyn FnMut(), expected: &[Report]) {
    poll();
    for item in expected {
        let actual = io.recv(0x81).unwrap();
        match *item {
            Keys(modifiers, keys) => {
                let mut expected = [0; 30];
                expected[..3].copy_from_slice(&[1, modifiers, keys]);
                assert_eq!(actual, expected);
            }
            Media([a, b, c, d]) => assert_eq!(actual, [3, a, 0, b, 0, c, 0, d, 0]),
            Mouse(buttons) => assert_eq!(actual, [2, buttons, 0, 0, 0, 0]),
        }
        poll();
    }
    assert_eq!(io.recv(0x81), None);
}

fn setup(io: &Io, events: &Events, poll: &mut dyn FnMut(), program: &str) {
    request(io, poll, "multiactions.map 2052 224 1 1 1 1\n");
    request(io, poll, &format!("macros.map {program} 0 0\n"));
    map_keys(io, poll, &[53980, Key::C as u16, 0x5041, 53852]);
    scan(events, 90, 2);
    scan(events, 92, 0);
    scan(events, 94, 0);
    keyboard_reports(io, poll, &[(0, C), (0, 0)]);
    scan(events, 100, TAP_HOLD);
    scan(events, 110, TAP_HOLD);
    keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
}

fn play(program: &str, expected: &[Report], shifted: bool) {
    for focus in [true, false] {
        session(|io, events, poll| {
            setup(io, events, poll, program);
            let bits = if focus {
                request(io, poll, "macros.trigger 0\n");
                TAP_HOLD
            } else {
                scan(events, 120, TAP_HOLD | TRIGGER);
                TAP_HOLD | TRIGGER
            };
            for now in 121..=145 {
                scan(events, now, bits);
            }
            reports(io, poll, expected);
            scan(events, 150, TAP_HOLD);
            scan(events, 151, TAP_HOLD);
            scan(events, 160, 0);
            scan(events, 161, 0);
            if shifted {
                keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
            } else {
                keyboard_reports(io, poll, &[(0, 0)]);
            }
        });
    }
}

#[test]
fn explicit_groups_send_keyboard_before_mouse_on_press_and_release() {
    play(
        "9 3 80 65 6 5 11 4 80 65 7 5 11",
        &[Keys(0, A), Keys(0, A | B), Mouse(1), Keys(0, A), Mouse(0)],
        false,
    );
}

#[test]
fn implicit_mouse_down_sends_the_keyboard_and_end_releases_the_button() {
    play(
        "3 80 65 6 5 7 5",
        &[
            Mouse(1),
            Keys(SHIFT, A | B),
            Keys(SHIFT, A),
            Keys(0, A),
            Mouse(0),
        ],
        false,
    );
    play("9 3 80 65", &[Mouse(1), Mouse(0)], true);
    play("3 80 65 3 80 65 4 80 65", &[Mouse(1), Mouse(0)], true);
}

#[test]
fn unmatched_mouse_up_releases_then_rebuilds_a_physical_button() {
    session(|io, events, poll| {
        setup(io, events, poll, "4 80 65 2 0 20");
        scan(events, 120, TAP_HOLD | BUTTON);
        reports(io, poll, &[Mouse(1)]);
        request(io, poll, "macros.trigger 0\n");
        for now in 121..=135 {
            scan(events, now, TAP_HOLD | BUTTON);
        }
        reports(io, poll, &[Mouse(0)]);
        for now in 136..=150 {
            scan(events, now, TAP_HOLD | BUTTON);
        }
        reports(io, poll, &[Mouse(1)]);
        scan(events, 160, TAP_HOLD);
        scan(events, 161, TAP_HOLD);
        reports(io, poll, &[Mouse(0)]);
        scan(events, 170, 0);
        scan(events, 171, 0);
        keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
    });
}

#[test]
fn warp_and_warp_end_do_not_generate_relative_movement_or_buttons() {
    play("5 80 37 5 80 96", &[], true);
}

#[test]
fn macro_wait_does_not_advance_the_move_or_scroll_clock() {
    for direction in [8, 17, 20] {
        session(|io, events, poll| {
            setup(
                io,
                events,
                poll,
                &format!("3 80 {direction} 2 1 0 4 80 {direction}"),
            );
            request(io, poll, "mouse.speed 112\n");
            request(io, poll, "macros.trigger 0\n");
            for now in [120, 121, 122, 150, 200, 300, 377, 378, 379, 380] {
                scan(events, now, TAP_HOLD);
                reports(io, poll, &[]);
            }
            scan(events, 390, 0);
            scan(events, 391, 0);
            keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
        });
    }
}

#[test]
fn consumer_usages_stay_latched_until_the_physical_rebuild() {
    play(
        "9 6 5 3 72 233 3 80 65 11 7 5 4 72 233 4 80 65 11",
        &[
            Keys(0, A),
            Keys(0, A | B),
            Media([233, 0, 0, 0]),
            Mouse(1),
            Keys(0, A),
            Mouse(0),
            Media([0; 4]),
        ],
        false,
    );
    play(
        "9 3 72 233 3 72 233 3 72 234 3 72 226 3 72 225",
        &[Media([233, 233, 234, 226]), Media([0; 4])],
        true,
    );
}

#[test]
fn blocked_mixed_groups_resume_in_order_without_losing_the_held_tap_hold() {
    session(|io, events, poll| {
        let group = "3 80 65 6 5 11 4 80 65 7 5 11 ";
        setup(io, events, poll, &format!("9 {}", group.repeat(20)));
        request(io, poll, "macros.trigger 0\n");
        io.limit_in(0x81, 0);
        for now in 120..=300 {
            scan(events, now, TAP_HOLD);
            poll();
        }
        assert_eq!(io.recv(0x81), None);
        assert_eq!(request(io, poll, "macros.memory\n"), b"2048 ");
        io.limit_in(0x81, 1);
        let mut received = Vec::new();
        for now in 301..=600 {
            scan(events, now, TAP_HOLD);
            poll();
            if let Some(report) = io.recv(0x81) {
                received.push(report);
            }
        }
        let key = |bits| {
            let mut report = vec![0; 30];
            report[0] = 1;
            report[2] = bits;
            report
        };
        let mut expected = vec![key(A)];
        for _ in 0..20 {
            expected.extend([
                key(A | B),
                vec![2, 1, 0, 0, 0, 0],
                key(A),
                vec![2, 0, 0, 0, 0, 0],
            ]);
        }
        assert_eq!(received.len(), expected.len());
        assert_eq!(received, expected);
        scan(events, 601, 0);
        scan(events, 602, 0);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn physical_release_and_usb_reset_during_a_paused_macro() {
    for reset in [false, true] {
        session(|io, events, poll| {
            setup(io, events, poll, &"8 5 ".repeat(30));
            request(io, poll, "macros.trigger 0\n");
            io.limit_in(0x81, 0);
            for now in 120..=155 {
                scan(events, now, TAP_HOLD);
                poll();
            }
            scan(events, 156, 0);
            scan(events, 157, 0);
            poll();
            if reset {
                io.event(super::Event::Reset);
                poll();
                io.limit_in(0x81, 16);
                super::address_and_configure(io, poll);
            } else {
                io.limit_in(0x81, 1);
            }
            let mut reports = Vec::new();
            for now in 158..=300 {
                scan(events, now, 0);
                poll();
                if let Some(report) = io.recv(0x81) {
                    assert_eq!(report[0], 1);
                    assert_eq!(report[1], 0);
                    reports.push(report[2]);
                }
            }
            if reset {
                assert!(reports.is_empty());
            } else {
                assert_eq!(reports.last(), Some(&0));
                assert_eq!(reports.first(), Some(&A));
                assert_eq!(
                    reports
                        .windows(2)
                        .filter(|pair| pair[0] & B == 0 && pair[1] & B != 0)
                        .count(),
                    30
                );
                let released = reports.iter().position(|bits| bits & A == 0).unwrap();
                assert!(released > 0 && released < 30);
                assert!(reports[released..].iter().all(|bits| bits & A == 0));
            }
        });
    }
}

#[test]
fn blocked_replacement_releases_published_keys_consumers_and_mouse_buttons() {
    for published in [false, true] {
        for blocked in [false, true] {
            session(|io, events, poll| {
                let send = if published { "11 " } else { "" };
                setup(
                    io,
                    events,
                    poll,
                    &format!("9 6 5 3 72 233 3 80 65 {send}2 3 232"),
                );
                request(io, poll, "macros.trigger 0\n");
                if blocked {
                    io.limit_in(0x81, 0);
                }
                for now in 120..=128 {
                    scan(events, now, TAP_HOLD);
                    poll();
                }
                replace_macros(io, &[8, 6, 0, 0]);
                poll();
                for now in 130..=138 {
                    scan(events, now, TAP_HOLD);
                    poll();
                }
                if blocked {
                    assert_eq!(io.recv(0x81), None);
                    io.limit_in(0x81, 1);
                }
                if published {
                    reports(
                        io,
                        poll,
                        &[
                            Keys(0, A),
                            Keys(0, A | B),
                            Media([233, 0, 0, 0]),
                            Mouse(1),
                            Keys(0, A),
                            Media([0; 4]),
                            Mouse(0),
                        ],
                    );
                } else {
                    reports(io, poll, &[]);
                }
                scan(events, 150, 0);
                scan(events, 151, 0);
                if published {
                    reports(io, poll, &[Keys(0, 0)]);
                } else {
                    reports(io, poll, &[Keys(SHIFT, 0), Keys(0, 0)]);
                }
                assert_eq!(incoming(io).replies, [QUERY]);
            });
        }
    }
}

#[test]
fn blocked_replacement_preserves_overlapping_physical_media_and_mouse_holds() {
    const MEDIA: u8 = Key::VolumeUp as u16 as u8;
    for physical_first in [true, false] {
        for mouse_first in [true, false] {
            session(|io, events, poll| {
                map_keys(io, poll, &[Key::VolumeUp as u16, 0x5041]);
                request(io, poll, "macros.map 9 3 72 233 3 80 67 11 2 3 232 0 0\n");
                scan(events, 100, 3);
                reports(io, poll, &[Media([MEDIA, 0, 0, 0]), Mouse(1)]);
                request(io, poll, "macros.trigger 0\n");
                io.limit_in(0x81, 0);
                for now in 101..=110 {
                    scan(events, now, 3);
                    poll();
                }
                let release = || {
                    scan(events, 120, if mouse_first { 1 } else { 2 });
                    scan(events, 121, 0);
                };
                if physical_first {
                    release();
                    poll();
                }
                replace_macros(io, &[8, 4, 0, 0]);
                poll();
                if physical_first {
                    scan(events, 122, 0);
                } else {
                    scan(events, 111, 3);
                    poll();
                    release();
                }
                poll();
                assert_eq!(incoming(io).replies, [QUERY]);
                assert_eq!(io.recv(0x81), None);
                io.limit_in(0x81, 1);
                let mut expected = vec![
                    Media([MEDIA, MEDIA, 0, 0]),
                    Mouse(3),
                    Media([MEDIA, 0, 0, 0]),
                ];
                if !physical_first {
                    expected.push(Mouse(1));
                }
                if !physical_first && mouse_first {
                    expected.extend([Mouse(0), Media([0; 4])]);
                } else {
                    expected.extend([Media([0; 4]), Mouse(0)]);
                }
                reports(io, poll, &expected);
                scan(events, 1200, 0);
                reports(io, poll, &[]);
            });
        }
    }
}
