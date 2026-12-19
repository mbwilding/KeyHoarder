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

#[test]
fn pending_qukey_follows_superkey_conversion_with_the_original_press_time() {
    for promote in [false, true] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 4 224 1 1 1 1\n");
            request(io, poll, "superkeys.holdstart 10\n");
            map_keys(io, poll, &[53980]);
            scan(events, 1, 1);
            scan(events, 200, 1);
            keyboard_reports(io, poll, &[]);
            if promote {
                request(io, poll, REPLACEMENT);
                scan(events, 201, 1);
                scan(events, 211, 1);
                keyboard_reports(io, poll, &[]);
                scan(events, 212, 1);
                keyboard_reports(io, poll, &[(0, D)]);
                scan(events, 213, 0);
            } else {
                request(io, poll, "superkeys.map 6 225\n");
                scan(events, 251, 1);
                keyboard_reports(io, poll, &[]);
                scan(events, 252, 1);
                keyboard_reports(io, poll, &[(2, 0)]);
                scan(events, 253, 0);
                scan(events, 254, 0);
            }
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn keymap_prefix_is_atomic_and_leaves_the_remaining_positions_untouched() {
    session(|io, events, poll| {
        map_keys(io, poll, &[Key::A as u16, Key::B as u16]);
        io.send(1, b"keymap.custom 6");
        poll();
        scan(events, 1, 1);
        keyboard_reports(io, poll, &[(0, A)]);
        request(io, poll, "\n");
        request(io, poll, "keymap.custom 7 65536\n");
        let map = request(io, poll, "keymap.custom\n");
        assert!(map.starts_with(b"6 5 0 "));
        assert_eq!(map.iter().filter(|&&b| b == b' ').count(), 800);
        scan(events, 2, 3);
        scan(events, 3, 2);
        scan(events, 4, 3);
        scan(events, 5, 0);
        keyboard_reports(io, poll, &[(0, A | B), (0, B), (0, C | B), (0, 0)]);
    });
}

#[test]
fn assigning_transparency_keeps_the_selected_source_until_a_layer_transition() {
    session(|io, events, poll| {
        let mut keys = [0; 81];
        keys[0] = Key::A as u16;
        keys[80] = Key::B as u16;
        map_keys(io, poll, &keys);
        request(io, poll, "layer.activate 1\n");
        super::lens(io, 2, 1);
        let prefix = format!("keymap.custom 6 {}65535\n", "0 ".repeat(79));
        request(io, poll, &prefix);
        request(io, poll, "keymap.custom 7\n");
        scan(events, 1, 1);
        scan(events, 2, 0);
        keyboard_reports(io, poll, &[]);
        request(io, poll, "layer.moveTo 1\n");
        super::lens(io, 2, 1);
        scan(events, 3, 1);
        scan(events, 4, 0);
        keyboard_reports(io, poll, &[(0, D), (0, 0)]);
    });
}

#[test]
fn bazecor_save_orders_cancel_the_tap_and_preserve_the_pending_qukey_deadline() {
    for superkeys_first in [true, false] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 4 5 6 7 8 1 5 224 1 1 1 1\n");
            map_keys(io, poll, &[53980, 53981]);
            scan(events, 1, 1);
            scan(events, 2, 0);
            scan(events, 3, 2);
            let update = "superkeys.map 6 7 4 5 8 1 5 225 1 1 1 1 0 0\n";
            let layout = format!("keymap.custom 53980 53981 7 {}\n", "0 ".repeat(797));
            if superkeys_first {
                request(io, poll, update);
                request(io, poll, &layout);
                request(io, poll, "keymap.onlyCustom 1\n");
            } else {
                request(io, poll, "macros.map 0 0\n");
                request(io, poll, &layout);
                request(io, poll, update);
            }
            scan(events, 147, 2);
            scan(events, 253, 2);
            keyboard_reports(io, poll, &[]);
            scan(events, 254, 2);
            keyboard_reports(io, poll, &[(2, 0)]);
            scan(events, 255, 0);
            scan(events, 256, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
            scan(events, 300, 1);
            scan(events, 301, 0);
            scan(events, 446, 0);
            keyboard_reports(io, poll, &[(0, C), (0, 0)]);
        });
    }
}
