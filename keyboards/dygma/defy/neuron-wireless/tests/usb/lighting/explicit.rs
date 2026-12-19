use super::{Events, Io, Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const SHIFT: u8 = 2;
const CTRL: u8 = 1;
const QUKEY: u8 = 1;

fn with_shifted_a(program: &str, check: impl FnOnce(&Io, &Events, &mut dyn FnMut())) {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 2052 224 1 1 1 1\n");
        request(io, poll, &format!("macros.map 9 {program} 0 0\n"));
        map_keys(io, poll, &[53980, Key::C as u16]);
        scan(events, 90, 2);
        scan(events, 92, 0);
        scan(events, 94, 0);
        keyboard_reports(io, poll, &[(0, C), (0, 0)]);
        scan(events, 100, QUKEY);
        scan(events, 110, QUKEY);
        keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
        request(io, poll, "macros.trigger 0\n");
        check(io, events, poll);
        scan(events, 180, QUKEY);
        scan(events, 190, 0);
        keyboard_reports(io, poll, &[]);
        scan(events, 191, 0);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

fn play(program: &str, reports: &[(u8, u8)]) {
    with_shifted_a(program, |io, events, poll| {
        for now in 120..=150 {
            scan(events, now, QUKEY);
        }
        keyboard_reports(io, poll, reports);
    });
}

#[test]
fn explicit_down_and_up_wait_for_send_report() {
    with_shifted_a("6 5 2 0 10 11 7 5 2 0 10 11", |io, events, poll| {
        for now in 120..=129 {
            scan(events, now, QUKEY);
        }
        keyboard_reports(io, poll, &[]);
        for now in 130..=139 {
            scan(events, now, QUKEY);
        }
        keyboard_reports(io, poll, &[(0, A), (0, A | B)]);
        for now in 140..=150 {
            scan(events, now, QUKEY);
        }
        keyboard_reports(io, poll, &[(0, A)]);
    });
}

#[test]
fn implicit_switch_does_not_flush_but_end_sends_remaining_keys() {
    play("6 5 10 7 5", &[(0, A)]);
    play("6 5 7 5 11", &[(0, A)]);
    play("6 5", &[(0, A), (0, A | B), (0, A)]);
    play("6 5 11 7 5", &[(0, A), (0, A | B), (0, A)]);
}

#[test]
fn explicit_chord_sends_the_last_usage_separately() {
    play(
        "3 1 5 6 6 11 4 1 5 7 6 11",
        &[
            (CTRL, A),
            (CTRL, A | B),
            (CTRL, A | B | C),
            (CTRL, A),
            (0, A),
        ],
    );
}

#[test]
fn explicit_releases_remove_physical_usages_until_the_next_matrix_scan() {
    play(
        "6 4 11 7 4 11",
        &[(SHIFT, 0), (0, 0), (0, A), (0, 0), (0, A)],
    );
    play("4 8 4 11", &[(SHIFT, 0), (0, 0), (0, A)]);
    play("6 4 7 4 11", &[(SHIFT, 0), (0, 0), (0, A)]);
}

#[test]
fn a_forced_tap_sends_buffered_keys_even_in_explicit_mode() {
    play(
        "6 5 8 6 7 5 11",
        &[(0, A), (0, A | B), (0, A | B | C), (0, A | B), (0, A)],
    );
}

#[test]
fn even_an_unchanged_explicit_report_applies_requested_modifiers() {
    play("11 6 5 11 7 5 11", &[(SHIFT, A | B), (SHIFT, A), (0, A)]);
}

#[test]
fn empty_sequences_still_publish_the_buffered_press() {
    for sequence in ["12 0 0", "13 0"] {
        play(
            &format!("6 5 {sequence} 7 5"),
            &[(0, A), (0, A | B), (0, A)],
        );
    }
}

#[test]
fn an_injected_led_tap_also_forces_the_keyboard_report() {
    play("6 5 5 67 0 7 5", &[(0, A), (0, A | B), (0, A)]);
}

#[test]
fn explicit_mode_can_press_forty_distinct_usages_at_once() {
    let mut program = String::new();
    for usage in 5..=44 {
        program.push_str(&format!("6 {usage} "));
    }
    program.push_str("11");
    with_shifted_a(&program, |io, events, poll| {
        for now in 120..=165 {
            scan(events, now, QUKEY);
        }
        for last in [4, 43, 44, 4] {
            let mut expected = [0; 30];
            expected[0] = 1;
            for usage in 4..=last {
                expected[2 + usage / 8] |= 1 << (usage % 8);
            }
            poll();
            assert_eq!(io.recv(0x81).unwrap(), expected);
        }
        keyboard_reports(io, poll, &[]);
    });
}

#[test]
fn replacement_cancels_the_visible_report_and_discards_the_unsent_group() {
    with_shifted_a("6 5 11 7 4 6 6 2 0 100 11", |io, events, poll| {
        for now in 120..=126 {
            scan(events, now, QUKEY);
        }
        keyboard_reports(io, poll, &[(0, A), (0, A | B)]);
        request(io, poll, "macros.map 0 0\n");
        scan(events, 127, QUKEY);
        keyboard_reports(io, poll, &[(0, A)]);
    });
}

#[test]
fn no_key_still_sends_an_implicit_report() {
    play("6 5 10 6 0 9 7 5", &[(0, A), (0, A | B), (0, A)]);
}
