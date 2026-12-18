use super::{Events, Io, Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const SHIFT: u8 = 2;
const QUKEY: u8 = 1;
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
        let actual = io.recv(0x83).unwrap();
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
    assert_eq!(io.recv(0x83), None);
}

fn setup(io: &Io, events: &Events, poll: &mut dyn FnMut(), program: &str) {
    request(io, poll, "superkeys.map 2052 224 1 1 1 1\n");
    request(io, poll, &format!("macros.map {program} 0 0\n"));
    map_keys(io, poll, &[53980, Key::C as u16, 0x5041, 53852]);
    scan(events, 90, 2);
    scan(events, 92, 0);
    scan(events, 94, 0);
    keyboard_reports(io, poll, &[(0, C), (0, 0)]);
    scan(events, 100, QUKEY);
    scan(events, 110, QUKEY);
    keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
}

fn play(program: &str, expected: &[Report], shifted: bool) {
    for focus in [true, false] {
        session(|io, events, poll| {
            setup(io, events, poll, program);
            let bits = if focus {
                request(io, poll, "macros.trigger 0\n");
                QUKEY
            } else {
                scan(events, 120, QUKEY | TRIGGER);
                QUKEY | TRIGGER
            };
            for now in 121..=145 {
                scan(events, now, bits);
            }
            reports(io, poll, expected);
            scan(events, 150, QUKEY);
            scan(events, 151, QUKEY);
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
        scan(events, 120, QUKEY | BUTTON);
        reports(io, poll, &[Mouse(1)]);
        request(io, poll, "macros.trigger 0\n");
        for now in 121..=135 {
            scan(events, now, QUKEY | BUTTON);
        }
        reports(io, poll, &[Mouse(0)]);
        for now in 136..=150 {
            scan(events, now, QUKEY | BUTTON);
        }
        reports(io, poll, &[Mouse(1)]);
        scan(events, 160, QUKEY);
        scan(events, 161, QUKEY);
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
                scan(events, now, QUKEY);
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
