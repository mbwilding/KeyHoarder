use super::{Io, Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const D: u8 = 1 << Key::D as u8;
const FIRST: &str = "multiactions.map 4 5 6 7 8 1\n";
const REPLACEMENT: &str = "multiactions.map 6 7 4 5 8 1\n";

fn setup(io: &Io, poll: &mut dyn FnMut()) {
    request(io, poll, FIRST);
    request(io, poll, "tap_hold.hold_ms 10\n");
    request(io, poll, "tap_hold.double_tap_ms 20\n");
    map_keys(io, poll, &[53980]);
}

fn replace_position(io: &Io, poll: &mut dyn FnMut()) {
    let keymap = format!("keymap.custom {} {}\n", Key::C as u16, "0 ".repeat(799));
    request(io, poll, &keymap);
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
fn assigning_transparency_keeps_the_selected_source_until_a_layer_transition() {
    session(|io, events, poll| {
        let mut keys = [0; 81];
        keys[0] = Key::A as u16;
        keys[80] = Key::B as u16;
        map_keys(io, poll, &keys);
        request(io, poll, "layer.activate 1\n");
        super::layer_event(io, 1);
        let prefix = format!("keymap.custom 6 {}65535\n", "0 ".repeat(79));
        request(io, poll, &prefix);
        request(io, poll, "keymap.custom 7\n");
        scan(events, 1, 1);
        scan(events, 2, 0);
        keyboard_reports(io, poll, &[]);
        request(io, poll, "layer.moveTo 1\n");
        super::layer_event(io, 1);
        scan(events, 3, 1);
        scan(events, 4, 0);
        keyboard_reports(io, poll, &[(0, D), (0, 0)]);
    });
}
