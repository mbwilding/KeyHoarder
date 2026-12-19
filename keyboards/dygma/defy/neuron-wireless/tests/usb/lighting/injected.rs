use super::{Events, Io, Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const SHIFT: u8 = 2;
const CTRL: u8 = 1;
const PLAIN_B: u16 = Key::B as u16;
const CTRL_B: u16 = 0x0100 | PLAIN_B;
const SHIFT_B: u16 = 0x0800 | PLAIN_B;
const PLAIN_A: u16 = Key::A as u16;
const QUKEY: u8 = 1;
const TRIGGER: u8 = 2;

fn shifted_a(io: &Io, events: &Events, poll: &mut dyn FnMut(), trigger: u16) {
    map_keys(io, poll, &[53980, trigger, Key::C as u16]);
    scan(events, 90, 4);
    scan(events, 92, 0);
    scan(events, 94, 0);
    keyboard_reports(io, poll, &[(0, C), (0, 0)]);
    scan(events, 100, QUKEY);
    scan(events, 110, QUKEY);
    keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
}

fn release(io: &Io, events: &Events, poll: &mut dyn FnMut(), shifted: bool) {
    scan(events, 180, QUKEY);
    scan(events, 190, 0);
    keyboard_reports(io, poll, &[]);
    scan(events, 191, 0);
    if shifted {
        keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
    } else {
        keyboard_reports(io, poll, &[(0, 0)]);
    }
}

#[test]
fn delayed_superkey_tap_replaces_the_mask_without_an_injected_release() {
    let cases: &[(u16, &[(u8, u8)])] = &[
        (PLAIN_B, &[(0, A), (0, A | B), (0, A)]),
        (CTRL_B, &[(CTRL, A), (CTRL, A | B), (CTRL, A), (0, A)]),
        (SHIFT_B, &[(SHIFT, A | B), (SHIFT, A)]),
        (PLAIN_A, &[(SHIFT, 0), (0, 0), (0, A)]),
    ];
    for &(tap, reports) in cases {
        session(|io, events, poll| {
            request(
                io,
                poll,
                &format!("superkeys.map 2052 224 1 1 1 1 {tap} 5 6 7 8 1\n"),
            );
            request(io, poll, "superkeys.timeout 20\n");
            shifted_a(io, events, poll, 53981);
            scan(events, 120, QUKEY | TRIGGER);
            scan(events, 130, QUKEY);
            scan(events, 150, QUKEY);
            keyboard_reports(io, poll, &[]);
            scan(events, 151, QUKEY);
            scan(events, 152, QUKEY);
            keyboard_reports(io, poll, reports);
            release(io, events, poll, tap == SHIFT_B);
        });
    }
}

#[test]
fn double_superkey_fallback_releases_the_shared_shift_flag_between_taps() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 2052 224 1 1 1 1 2053 5 6 1 8 1\n");
        request(io, poll, "superkeys.timeout 20\n");
        shifted_a(io, events, poll, 53981);
        scan(events, 120, QUKEY | TRIGGER);
        scan(events, 130, QUKEY);
        scan(events, 131, QUKEY);
        scan(events, 140, QUKEY | TRIGGER);
        scan(events, 146, QUKEY);
        scan(events, 166, QUKEY);
        keyboard_reports(io, poll, &[]);
        scan(events, 167, QUKEY);
        scan(events, 168, QUKEY);
        keyboard_reports(
            io,
            poll,
            &[
                (SHIFT, A | B),
                (SHIFT, A),
                (0, A),
                (SHIFT, A),
                (SHIFT, A | B),
                (SHIFT, A),
                (0, A),
            ],
        );
        release(io, events, poll, false);
    });
}

#[test]
fn macro_key_and_configuration_trigger_release_flags_and_reassert_a_duplicate_usage() {
    let cases: &[(&str, &[(u8, u8)])] = &[
        ("8 5", &[(0, A), (0, A | B), (0, A)]),
        ("9 8 5", &[(0, A), (0, A | B), (0, A)]),
        ("5 1 5", &[(CTRL, A), (CTRL, A | B), (CTRL, A), (0, A)]),
        ("5 8 5", &[(SHIFT, A | B), (SHIFT, A), (0, A)]),
        ("8 4", &[(SHIFT, 0), (0, 0), (0, A), (0, 0), (0, A)]),
        (
            "13 4 5 0",
            &[(SHIFT, 0), (0, 0), (0, A), (0, 0), (0, B), (0, 0), (0, A)],
        ),
    ];
    for &(tap, reports) in cases {
        for focus in [false, true] {
            session(|io, events, poll| {
                request(io, poll, "superkeys.map 2052 224 1 1 1 1\n");
                request(io, poll, &format!("macros.map {tap} 0 0\n"));
                shifted_a(io, events, poll, 53852);
                if focus {
                    request(io, poll, "macros.trigger 0\n");
                } else {
                    scan(events, 120, QUKEY | TRIGGER);
                }
                for now in 121..=128 {
                    scan(events, now, if focus { QUKEY } else { QUKEY | TRIGGER });
                }
                keyboard_reports(io, poll, reports);
                scan(events, 130, QUKEY);
                scan(events, 131, QUKEY);
                release(io, events, poll, false);
            });
        }
    }
}

#[test]
fn duplicate_macro_release_ends_on_replacement_or_a_fresh_physical_press() {
    for replace in [false, true] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 2052 224 1 1 1 1\n");
            request(io, poll, "macros.map 8 4 2 3 232 0 0\n");
            shifted_a(io, events, poll, 53852);
            request(io, poll, "macros.trigger 0\n");
            for now in 121..=124 {
                scan(events, now, QUKEY);
            }
            keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0), (0, A), (0, 0)]);
            if replace {
                request(io, poll, "macros.map 0 0\n");
                scan(events, 125, QUKEY);
                keyboard_reports(io, poll, &[(0, A)]);
            } else {
                scan(events, 125, 0);
                scan(events, 126, 0);
                keyboard_reports(io, poll, &[]);
                scan(events, 130, QUKEY);
                keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
            }
            release(io, events, poll, !replace);
        });
    }
}

#[test]
fn injected_letters_keep_the_modifier_usage_and_its_attached_flags() {
    for trigger in [53981, 53852] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 2052 736 1 1 1 1 5 5 6 7 8 1\n");
            request(io, poll, "superkeys.timeout 20\n");
            request(io, poll, "macros.map 8 5 0 0\n");
            map_keys(io, poll, &[53980, trigger]);
            scan(events, 100, QUKEY);
            scan(events, 351, QUKEY);
            let ctrl_alt = 5;
            keyboard_reports(io, poll, &[(ctrl_alt, 0)]);
            scan(events, 360, QUKEY | TRIGGER);
            for now in 361..=364 {
                scan(events, now, QUKEY | TRIGGER);
            }
            for now in [370, 371, 391, 392] {
                scan(events, now, QUKEY);
            }
            keyboard_reports(io, poll, &[(ctrl_alt, B), (ctrl_alt, 0)]);
            scan(events, 400, 0);
            scan(events, 401, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}
