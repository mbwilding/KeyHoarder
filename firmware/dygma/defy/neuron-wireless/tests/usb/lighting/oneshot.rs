use super::{Events, Io, Key, keyboard_reports, layer_event, map_keys, request, scan, session};
use crate::commands::{QUERY, incoming, replace_macros};

const OSM_CTRL: u16 = 0xc001;
const OSM_SHIFT: u16 = 0xc002;
const OSL_ONE: u16 = 0xc00a;
const MACRO: u16 = 53852;
const SHIFT: u8 = 2;
const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;

fn play(io: &Io, events: &Events, poll: &mut dyn FnMut(), focus: bool, held: u8) {
    if focus {
        request(io, poll, "macros.trigger 0\n");
    }
    for now in 120..=145 {
        scan(events, now, if focus { held } else { held | 2 });
    }
    scan(events, 146, held);
    scan(events, 147, held);
}

#[test]
fn released_oneshot_modifiers_return_only_for_the_outer_cycle_report() {
    for index in 0..8 {
        for focus in [false, true] {
            session(|io, events, poll| {
                map_keys(io, poll, &[OSM_CTRL + index, MACRO, Key::A as u16]);
                request(io, poll, "macros.map 8 5 0 0\n");
                scan(events, 100, 1);
                scan(events, 101, 0);
                let modifier = 1 << index;
                keyboard_reports(io, poll, &[(modifier, 0)]);
                play(io, events, poll, focus, 0);
                keyboard_reports(io, poll, &[(0, 0), (0, B), (0, 0), (modifier, 0), (0, 0)]);
                scan(events, 160, 4);
                scan(events, 161, 0);
                scan(events, 162, 0);
                keyboard_reports(io, poll, &[(0, A), (0, 0)]);
            });
        }
    }
}

#[test]
fn child_end_defers_oneshot_cancellation_until_parent_has_returned() {
    for focus in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[OSM_SHIFT, MACRO]);
            request(io, poll, "macros.map 5 210 93 8 4 0 8 5 0 0\n");
            scan(events, 100, 1);
            scan(events, 101, 0);
            keyboard_reports(io, poll, &[(SHIFT, 0)]);
            play(io, events, poll, focus, 0);
            keyboard_reports(
                io,
                poll,
                &[(0, 0), (0, B), (0, 0), (0, A), (0, 0), (SHIFT, 0), (0, 0)],
            );
        });
    }
}

#[test]
fn injected_oneshot_operands_never_arm_a_modifier_or_layer() {
    for focus in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[Key::A as u16, MACRO]);
            request(io, poll, "macros.map 3 192 2 5 192 10 8 5 4 192 2 0 0\n");
            play(io, events, poll, focus, 0);
            keyboard_reports(io, poll, &[(0, B), (0, 0)]);
            assert_eq!(request(io, poll, "layer.isActive 1\n"), b"false ");
            scan(events, 160, 1);
            scan(events, 161, 0);
            scan(events, 162, 0);
            keyboard_reports(io, poll, &[(0, A), (0, 0)]);
        });
    }
}

#[test]
fn held_and_double_tapped_modifiers_survive_macro_end() {
    for sticky in [false, true] {
        for focus in [false, true] {
            session(|io, events, poll| {
                map_keys(io, poll, &[OSM_SHIFT, MACRO, Key::A as u16]);
                request(io, poll, "macros.map 8 5 0 0\n");
                scan(events, 100, 1);
                if sticky {
                    scan(events, 101, 0);
                    scan(events, 110, 1);
                    scan(events, 111, 0);
                }
                keyboard_reports(io, poll, &[(SHIFT, 0)]);
                play(io, events, poll, focus, u8::from(!sticky));
                keyboard_reports(io, poll, &[(0, 0), (0, B), (0, 0), (SHIFT, 0)]);
                scan(events, 150, 0);
                scan(events, 160, 4);
                scan(events, 161, 4);
                scan(events, 162, 0);
                scan(events, 163, 0);
                if sticky {
                    keyboard_reports(io, poll, &[(SHIFT, A), (SHIFT, 0)]);
                    scan(events, 170, 1);
                    scan(events, 171, 0);
                    keyboard_reports(io, poll, &[(0, 0)]);
                } else {
                    keyboard_reports(io, poll, &[(SHIFT, A), (0, A), (0, 0)]);
                }
            });
        }
    }
}

#[test]
fn oneshot_layer_selects_the_trigger_and_releases_after_the_last_report() {
    for focus in [false, true] {
        session(|io, events, poll| {
            let mut keys = [0; 82];
            keys[0] = OSL_ONE;
            keys[1] = Key::A as u16;
            keys[81] = MACRO;
            map_keys(io, poll, &keys);
            request(io, poll, "macros.map 8 5 2 0 100 0 0\n");
            scan(events, 100, 1);
            scan(events, 101, 0);
            poll();
            layer_event(io, 1);
            play(io, events, poll, focus, 0);
            keyboard_reports(io, poll, &[(0, B), (0, 0)]);
            assert_eq!(request(io, poll, "layer.isActive 1\n"), b"true ");
            scan(events, 250, 0);
            scan(events, 251, 0);
            assert_eq!(request(io, poll, "layer.isActive 1\n"), b"false ");
            layer_event(io, 0);
            scan(events, 260, 2);
            scan(events, 261, 0);
            scan(events, 262, 0);
            keyboard_reports(io, poll, &[(0, A), (0, 0)]);
        });
    }
}

#[test]
fn released_modifier_expires_only_after_the_strict_wrapping_timeout() {
    for start in [100, 65_500] {
        session(|io, events, poll| {
            map_keys(io, poll, &[OSM_SHIFT]);
            scan(events, start, 1);
            scan(events, start + 250, 0);
            scan(events, start + 2500, 0);
            keyboard_reports(io, poll, &[(SHIFT, 0)]);
            scan(events, start + 2501, 0);
            scan(events, start + 2502, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
            scan(events, start + 2600, 1);
            scan(events, start + 2851, 0);
            scan(events, start + 2852, 0);
            keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
        });
    }
}

#[test]
fn hidden_group_meets_oneshot_on_final_send_but_explicit_send_precedes_it() {
    for explicit_send in [false, true] {
        for focus in [false, true] {
            session(|io, events, poll| {
                map_keys(io, poll, &[OSM_SHIFT, MACRO]);
                let send = if explicit_send { "11 " } else { "" };
                request(io, poll, &format!("macros.map 9 6 5 {send}0 0\n"));
                scan(events, 100, 1);
                scan(events, 101, 0);
                keyboard_reports(io, poll, &[(SHIFT, 0)]);
                play(io, events, poll, focus, 0);
                if explicit_send {
                    keyboard_reports(io, poll, &[(0, 0), (0, B), (SHIFT, B), (SHIFT, 0), (0, 0)]);
                } else {
                    keyboard_reports(io, poll, &[(SHIFT, B), (SHIFT, 0), (0, 0)]);
                }
            });
        }
    }
}

#[test]
fn holding_one_modifier_protects_the_other_across_macro_end() {
    for focus in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[OSM_SHIFT, MACRO, OSM_CTRL, Key::A as u16]);
            request(io, poll, "macros.map 8 5 0 0\n");
            scan(events, 100, 1);
            scan(events, 101, 0);
            scan(events, 110, 4);
            keyboard_reports(io, poll, &[(SHIFT, 0), (3, 0)]);
            play(io, events, poll, focus, 4);
            keyboard_reports(io, poll, &[(0, 0), (0, B), (0, 0), (3, 0)]);
            scan(events, 150, 0);
            scan(events, 160, 8);
            scan(events, 161, 8);
            scan(events, 162, 0);
            scan(events, 163, 0);
            keyboard_reports(io, poll, &[(3, A), (0, A), (0, 0)]);
        });
    }
}

#[test]
fn autoshift_tap_consumes_the_modifier_before_an_interrupting_macro() {
    for interrupt in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[OSM_SHIFT, MACRO, 0xd367]);
            request(io, poll, "auto_shift.enabled 1\n");
            request(io, poll, "macros.map 8 5 0 0\n");
            scan(events, 100, 1);
            scan(events, 101, 0);
            scan(events, 110, 4);
            keyboard_reports(io, poll, &[(SHIFT, 0)]);
            if !interrupt {
                scan(events, 115, 0);
            }
            play(io, events, poll, false, if interrupt { 4 } else { 0 });
            scan(events, 150, 0);
            scan(events, 151, 0);
            keyboard_reports(io, poll, &[(SHIFT, A), (SHIFT, 0), (0, 0), (0, B), (0, 0)]);
        });
    }
}

#[test]
fn empty_root_still_consumes_a_released_modifier_and_implicit_down_sends_before_end() {
    for focus in [false, true] {
        for empty in [false, true] {
            session(|io, events, poll| {
                map_keys(io, poll, &[OSM_SHIFT, MACRO]);
                request(
                    io,
                    poll,
                    if empty {
                        "macros.map 0 0\n"
                    } else {
                        "macros.map 6 5 0 0\n"
                    },
                );
                scan(events, 100, 1);
                scan(events, 101, 0);
                keyboard_reports(io, poll, &[(SHIFT, 0)]);
                play(io, events, poll, focus, 0);
                if empty {
                    keyboard_reports(io, poll, &[(0, 0)]);
                } else {
                    keyboard_reports(io, poll, &[(0, 0), (0, B), (SHIFT, B), (SHIFT, 0), (0, 0)]);
                }
            });
        }
    }
}

#[test]
fn each_layer_survives_a_long_nested_wait_and_cancels_once_the_parent_returns() {
    for layer in 0..8 {
        for focus in [false, true] {
            session(|io, events, poll| {
                let mut keys = [0; 640];
                keys[0] = OSL_ONE - 1 + layer;
                keys[80 * usize::from(layer) + 1] = MACRO;
                map_keys(io, poll, &keys);
                request(io, poll, "macros.map 3 210 93 8 4 0 2 11 184 8 5 0 0\n");
                scan(events, 100, 1);
                scan(events, 101, 0);
                poll();
                if layer != 0 {
                    layer_event(io, layer as u8);
                }
                play(io, events, poll, focus, 0);
                scan(events, 2700, 0);
                let query = format!("layer.isActive {layer}\n");
                assert_eq!(request(io, poll, &query), b"true ");
                for now in 3200..3220 {
                    scan(events, now, 0);
                }
                assert_eq!(request(io, poll, &query), b"false ");
                for usage in [B, 0, A, 0] {
                    let mut expected = [0; 30];
                    expected[0] = 1;
                    expected[2] = usage;
                    assert_eq!(io.recv(0x81).unwrap(), expected);
                    poll();
                }
                layer_event(io, 0);
                keyboard_reports(io, poll, &[]);
            });
        }
    }
}

#[test]
fn a_sticky_modifier_and_a_waiting_child_are_cleared_by_usb_reset() {
    session(|io, events, poll| {
        map_keys(io, poll, &[OSM_SHIFT, MACRO, Key::A as u16]);
        request(io, poll, "macros.map 3 210 93 0 2 0 150 8 5 0 0\n");
        for (now, bits) in [(100, 1), (101, 0), (110, 1), (111, 0)] {
            scan(events, now, bits);
        }
        keyboard_reports(io, poll, &[(SHIFT, 0)]);
        play(io, events, poll, true, 0);
        io.event(super::Event::Reset);
        poll();
        super::address_and_configure(io, poll);
        for now in 300..310 {
            scan(events, now, 0);
        }
        scan(events, 320, 4);
        scan(events, 321, 0);
        scan(events, 322, 0);
        keyboard_reports(io, poll, &[(0, A), (0, 0)]);
    });
}

#[test]
fn replacement_does_not_leave_a_released_oneshot_for_the_next_key() {
    for focus in [false, true] {
        for program in ["2 3 232", "5 210 93 0 2 3 232", "8 5 2 3 232"] {
            session(|io, events, poll| {
                map_keys(io, poll, &[OSM_SHIFT, MACRO, Key::A as u16]);
                request(io, poll, &format!("macros.map {program} 0 0\n"));
                scan(events, 100, 1);
                scan(events, 101, 0);
                keyboard_reports(io, poll, &[(SHIFT, 0)]);
                play(io, events, poll, focus, 0);
                let published = program.starts_with('8');
                keyboard_reports(
                    io,
                    poll,
                    if published {
                        &[(0, 0), (0, B), (0, 0)]
                    } else {
                        &[]
                    },
                );
                replace_macros(io, &[8, 6, 0, 0]);
                poll();
                for now in 150..155 {
                    scan(events, now, 0);
                }
                keyboard_reports(io, poll, if published { &[] } else { &[(0, 0)] });
                scan(events, 160, 4);
                scan(events, 161, 0);
                scan(events, 162, 0);
                keyboard_reports(io, poll, &[(0, A), (0, 0)]);
                assert_eq!(incoming(io).replies, [QUERY]);
            });
        }
    }
}

#[test]
fn replacement_protects_held_sticky_and_unused_oneshots() {
    for sticky in [false, true] {
        for playing in [false, true] {
            session(|io, events, poll| {
                map_keys(io, poll, &[OSM_SHIFT, MACRO, Key::A as u16]);
                request(io, poll, "macros.map 2 3 232 0 0\n");
                scan(events, 100, 1);
                if sticky || !playing {
                    scan(events, 101, 0);
                }
                if sticky {
                    scan(events, 110, 1);
                    scan(events, 111, 0);
                }
                keyboard_reports(io, poll, &[(SHIFT, 0)]);
                if playing {
                    play(io, events, poll, true, u8::from(!sticky));
                }
                replace_macros(io, &[8, 6, 0, 0]);
                poll();
                scan(events, 150, 0);
                scan(events, 160, 4);
                scan(events, 161, 4);
                scan(events, 162, 0);
                scan(events, 163, 0);
                if sticky {
                    keyboard_reports(io, poll, &[(SHIFT, A), (SHIFT, 0)]);
                    scan(events, 170, 1);
                    scan(events, 171, 0);
                    keyboard_reports(io, poll, &[(0, 0)]);
                } else {
                    keyboard_reports(io, poll, &[(SHIFT, A), (0, A), (0, 0)]);
                }
                assert_eq!(incoming(io).replies, [QUERY]);
            });
        }
    }
}

#[test]
fn replacement_clears_released_oneshot_layers_before_an_immediate_press() {
    for layer in 1..8 {
        session(|io, events, poll| {
            let mut keys = [0; 640];
            keys[0] = OSL_ONE + layer - 1;
            keys[1] = Key::A as u16;
            keys[usize::from(layer) * 80 + 1] = Key::B as u16;
            map_keys(io, poll, &keys);
            request(io, poll, "macros.map 5 210 93 0 2 3 232 0 0\n");
            scan(events, 100, 1);
            scan(events, 101, 0);
            poll();
            layer_event(io, layer as u8);
            play(io, events, poll, true, 0);
            replace_macros(io, &[8, 6, 0, 0]);
            poll();
            layer_event(io, 0);
            scan(events, 150, 2);
            scan(events, 151, 0);
            scan(events, 152, 0);
            keyboard_reports(io, poll, &[(0, A), (0, 0)]);
            assert_eq!(incoming(io).replies, [QUERY]);
        });
    }
}
