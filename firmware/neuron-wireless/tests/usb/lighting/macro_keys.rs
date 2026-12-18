use super::{Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;
const QUKEY: u8 = 1;
const TRIGGER: u8 = 2;

#[derive(Clone, Copy)]
enum Held {
    ShiftA,
    CtrlAlt,
}

fn check(held: Held, program: &str, expected: &[(u8, u8)]) {
    for focus in [false, true] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 2052 736 1 1 1 1\n");
            request(io, poll, &format!("macros.map {program} 0 0\n"));
            map_keys(io, poll, &[53980, 53852, Key::C as u16]);
            match held {
                Held::ShiftA => {
                    scan(events, 90, 4);
                    scan(events, 92, 0);
                    scan(events, 94, 0);
                    keyboard_reports(io, poll, &[(0, C), (0, 0)]);
                    scan(events, 100, QUKEY);
                    scan(events, 110, QUKEY);
                    keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
                }
                Held::CtrlAlt => {
                    scan(events, 100, QUKEY);
                    scan(events, 351, QUKEY);
                    keyboard_reports(io, poll, &[(CTRL | ALT, 0)]);
                }
            }
            let bits = if focus {
                request(io, poll, "macros.trigger 0\n");
                QUKEY
            } else {
                scan(events, 360, QUKEY | TRIGGER);
                QUKEY | TRIGGER
            };
            for now in 361..=375 {
                scan(events, now, bits);
            }
            keyboard_reports(io, poll, expected);
            scan(events, 380, QUKEY);
            scan(events, 381, QUKEY);
            scan(events, 390, 0);
            keyboard_reports(io, poll, &[]);
            scan(events, 391, 0);
            if matches!(held, Held::ShiftA) && expected.last().is_none_or(|&r| r == (SHIFT, A)) {
                keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
            } else {
                keyboard_reports(io, poll, &[(0, 0)]);
            }
        });
    }
}

fn shifted(program: &str, expected: &[(u8, u8)]) {
    check(Held::ShiftA, program, expected);
}

#[test]
fn implicit_down_and_up_replace_the_flag_mask_and_release_before_changing_modifiers() {
    shifted("6 5 7 5", &[(0, A), (0, A | B), (0, A)]);
    shifted(
        "3 1 5 4 1 5",
        &[(CTRL, A), (CTRL, A | B), (CTRL, A), (0, A)],
    );
    shifted("3 8 5 4 8 5", &[(SHIFT, A | B), (SHIFT, A), (0, A)]);
    shifted("6 225 7 225", &[(0, A)]);
}

#[test]
fn releasing_a_physical_usage_needs_no_matching_macro_down() {
    shifted("7 4", &[(SHIFT, 0), (SHIFT, A)]);
    shifted("4 8 4", &[(SHIFT, 0), (0, 0), (0, A)]);
    shifted("4 8 5", &[(0, A)]);
    shifted("7 225", &[]);
}

#[test]
fn duplicate_usage_is_retriggered_and_restored_only_after_playback() {
    shifted(
        "6 4 7 4 6 5 7 5",
        &[(SHIFT, 0), (0, 0), (0, A), (0, 0), (0, B), (0, 0), (0, A)],
    );
    shifted(
        "6 5 6 5 7 5",
        &[(0, A), (0, A | B), (0, A), (0, A | B), (0, A)],
    );
}

#[test]
fn implicit_reports_retain_applied_modifiers_until_an_up_clears_their_flags() {
    shifted("3 8 5 7 5", &[(SHIFT, A | B), (SHIFT, A)]);
    shifted(
        "3 8 5 6 6 7 5 7 6",
        &[
            (SHIFT, A | B),
            (SHIFT, A | B | C),
            (SHIFT, A | C),
            (SHIFT, A),
            (0, A),
        ],
    );
    shifted(
        "3 1 5 3 1 6 4 1 5 4 1 6",
        &[
            (CTRL, A),
            (CTRL, A | B),
            (CTRL, A | B | C),
            (CTRL, A | C),
            (0, A | C),
            (0, A),
        ],
    );
}

#[test]
fn overlapping_modifier_release_temporarily_clears_the_physical_key_or_attached_flag() {
    check(Held::CtrlAlt, "6 224 7 224", &[(ALT, 0), (CTRL | ALT, 0)]);
    check(Held::CtrlAlt, "7 226", &[(CTRL, 0), (CTRL | ALT, 0)]);
    check(
        Held::CtrlAlt,
        "3 1 5 4 1 5",
        &[(CTRL | ALT, B), (CTRL | ALT, 0), (ALT, 0), (CTRL | ALT, 0)],
    );
}

#[test]
fn end_discards_unreleased_usages_and_retains_only_the_physical_keys_allowed_by_the_last_mask() {
    shifted("6 5", &[(0, A), (0, A | B), (0, A)]);
    shifted("3 8 5", &[(SHIFT, A | B), (SHIFT, A)]);
    shifted("3 1 5", &[(CTRL, A), (CTRL, A | B), (CTRL, A), (0, A)]);
}
