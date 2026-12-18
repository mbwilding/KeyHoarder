use super::{Io, Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const D: u8 = 1 << Key::D as u8;
const FIRST: &str = "superkeys.map 4 5 6 7 8 1\n";
const REPLACEMENT: &str = "superkeys.map 6 7 4 5 8 1\n";

fn setup(io: &Io, poll: &mut dyn FnMut()) {
    request(io, poll, FIRST);
    request(io, poll, "superkeys.holdstart 10\n");
    request(io, poll, "superkeys.timeout 20\n");
    map_keys(io, poll, &[53980]);
}

fn replace_position(io: &Io, poll: &mut dyn FnMut()) {
    let keymap = format!("keymap.custom {} {}\n", Key::C as u16, "0 ".repeat(799));
    request(io, poll, &keymap);
}

#[test]
fn custom_keymap_replacement_preserves_the_old_gesture_until_release() {
    for held in [false, true] {
        session(|io, events, poll| {
            setup(io, poll);
            scan(events, 100, 1);
            replace_position(io, poll);
            scan(events, 109, 1);
            keyboard_reports(io, poll, &[]);
            if held {
                scan(events, 111, 1);
                keyboard_reports(io, poll, &[(0, B)]);
                scan(events, 112, 0);
                keyboard_reports(io, poll, &[(0, 0)]);
            } else {
                scan(events, 110, 0);
                scan(events, 131, 0);
                keyboard_reports(io, poll, &[(0, A), (0, 0)]);
            }
            scan(events, 150, 1);
            scan(events, 151, 0);
            keyboard_reports(io, poll, &[(0, C), (0, 0)]);
        });
    }
}

#[test]
fn custom_keymap_replacement_keeps_a_released_tap_pending() {
    session(|io, events, poll| {
        setup(io, poll);
        scan(events, 1, 1);
        scan(events, 2, 0);
        replace_position(io, poll);
        scan(events, 22, 0);
        keyboard_reports(io, poll, &[]);
        scan(events, 23, 0);
        keyboard_reports(io, poll, &[(0, A), (0, 0)]);
    });
}

#[test]
fn superkey_map_reload_cancels_pending_gestures_even_for_unchanged_records() {
    for replacement in [FIRST, REPLACEMENT, "superkeys.map 6\n"] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 4 5 6 7 8 1 5 4 7 6 8 1\n");
            request(io, poll, "superkeys.timeout 20\n");
            map_keys(io, poll, &[53980, 53981]);
            scan(events, 1, 2);
            scan(events, 2, 0);
            request(io, poll, replacement);
            scan(events, 23, 0);
            keyboard_reports(io, poll, &[]);
            scan(events, 30, 2);
            scan(events, 31, 0);
            scan(events, 52, 0);
            keyboard_reports(io, poll, &[(0, B), (0, 0)]);
        });
    }
}

#[test]
fn superkey_table_replacement_drops_unresolved_state_and_rearms_cleanly() {
    for released in [false, true] {
        session(|io, events, poll| {
            setup(io, poll);
            scan(events, 1, 1);
            if released {
                scan(events, 2, 0);
            }
            request(io, poll, REPLACEMENT);
            scan(events, 12, u8::from(!released));
            scan(events, 13, 0);
            scan(events, 34, 0);
            keyboard_reports(io, poll, &[]);
            scan(events, 40, 1);
            scan(events, 41, 0);
            scan(events, 62, 0);
            keyboard_reports(io, poll, &[(0, C), (0, 0)]);
        });
    }
}

#[test]
fn either_table_edit_keeps_an_already_reported_hold_until_key_up() {
    for custom in [false, true] {
        session(|io, events, poll| {
            setup(io, poll);
            scan(events, 1, 1);
            scan(events, 12, 1);
            keyboard_reports(io, poll, &[(0, B)]);
            if custom {
                replace_position(io, poll);
            } else {
                request(io, poll, REPLACEMENT);
            }
            scan(events, 33, 1);
            keyboard_reports(io, poll, &[]);
            scan(events, 34, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
            scan(events, 60, 1);
            scan(events, 71, 1);
            scan(events, 72, 0);
            keyboard_reports(io, poll, &[(0, if custom { C } else { D }), (0, 0)]);
        });
    }
}

#[test]
fn superkey_reads_and_timer_edits_keep_gesture_timestamps() {
    session(|io, events, poll| {
        setup(io, poll);
        scan(events, 10, 1);
        scan(events, 11, 0);
        assert!(request(io, poll, "superkeys.map\n").starts_with(b"4 5 6 7 8 1 "));
        request(io, poll, "superkeys.timeout 30\n");
        scan(events, 41, 0);
        keyboard_reports(io, poll, &[]);
        scan(events, 42, 0);
        keyboard_reports(io, poll, &[(0, A), (0, 0)]);
        scan(events, 50, 1);
        request(io, poll, "superkeys.holdstart 20\n");
        scan(events, 70, 1);
        keyboard_reports(io, poll, &[]);
        scan(events, 71, 1);
        scan(events, 72, 0);
        keyboard_reports(io, poll, &[(0, B), (0, 0)]);
    });
}

#[test]
fn unfinished_superkey_upload_leaves_old_gestures_active_until_newline() {
    session(|io, events, poll| {
        setup(io, poll);
        scan(events, 1, 1);
        scan(events, 2, 0);
        io.send(1, REPLACEMENT.trim_end().as_bytes());
        poll();
        assert_eq!(io.recv(0x82), None);
        scan(events, 23, 0);
        keyboard_reports(io, poll, &[(0, A), (0, 0)]);
        scan(events, 30, 1);
        scan(events, 31, 0);
        request(io, poll, "\n");
        scan(events, 52, 0);
        keyboard_reports(io, poll, &[]);
        scan(events, 60, 1);
        scan(events, 61, 0);
        scan(events, 82, 0);
        keyboard_reports(io, poll, &[(0, C), (0, 0)]);
    });
}
