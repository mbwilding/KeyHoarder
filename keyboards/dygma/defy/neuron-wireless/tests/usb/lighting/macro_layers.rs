use super::{Events, Io, Key, keyboard_reports, lens, map_keys, request, scan, session};

const TRIGGER: u16 = 53852;
const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;

fn run(program: &str, keys: &[u16], test: impl Fn(&Io, &Events, &mut dyn FnMut(), u8)) {
    for focus in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, keys);
            request(io, poll, &format!("macros.map {program} 0 0\n"));
            if focus {
                request(io, poll, "macros.trigger 0\n");
            }
            test(io, events, poll, u8::from(!focus));
        });
    }
}

fn layers(io: &Io, poll: &mut dyn FnMut(), changes: &[u8], active: &[u8]) {
    let state: String = (0..32)
        .map(|id| if active.contains(&id) { "1 " } else { "0 " })
        .collect();
    assert_eq!(
        String::from_utf8(request(io, poll, "layer.state\n")).unwrap(),
        state
    );
    for &id in changes {
        lens(io, 2, id);
    }
    assert_eq!(io.recv(0x83), None);
}

fn check(program: &str, changes: &[u8], active: &[u8]) {
    run(program, &[TRIGGER], |io, events, poll, trigger| {
        for now in 100..=150 {
            scan(events, now, trigger);
            poll();
        }
        scan(events, 151, 0);
        scan(events, 152, 0);
        layers(io, poll, changes, active);
    });
}

#[test]
fn toggle_and_move_only_act_on_down_and_repeated_moves_notify() {
    check("4 68 1 4 68 85 5 68 0", &[], &[0]);
    check("5 68 1 5 68 3 5 68 1", &[1, 3, 3], &[0, 3]);
    check("3 68 3 3 68 3 5 68 2", &[3, 0, 2], &[0, 2]);
    check("5 68 3 5 68 86 5 68 86 5 68 0", &[3, 2, 2, 0], &[0, 2]);
    check("5 68 9 5 68 10 5 68 52 5 68 94", &[9, 0], &[0]);
}

#[test]
fn injected_shift_is_an_edge_and_does_not_own_a_physical_hold() {
    check("3 68 43 3 68 43 4 68 43", &[1, 0], &[0]);
    check("5 68 2 4 68 44 4 68 44", &[2, 0], &[0]);
    check("3 68 43", &[1], &[0, 1]);
    check("12 68 43 68 45 0 0", &[1, 0, 3, 0], &[0]);
    check("5 69 1 5 69 43 5 69 85", &[], &[0]);
}

#[test]
fn next_and_previous_resolve_the_current_top_on_each_edge() {
    check("5 68 76", &[1, 0], &[0]);
    check("5 68 3 5 68 75", &[3, 0, 1], &[0, 1]);
    check("3 68 76 5 68 5 4 68 76", &[1, 5, 1], &[0, 1]);
    check("5 68 9 5 68 76", &[9, 0], &[0]);
    check("5 68 2 3 68 75 5 68 6 4 68 75", &[2, 0, 6, 7], &[0, 6, 7]);
}

#[test]
fn explicit_child_changes_the_live_layer_before_the_parent_publishes_keys() {
    run(
        "9 6 5 3 210 93 2 0 100 11 7 5 11 0 9 3 68 43",
        &[TRIGGER],
        |io, events, poll, trigger| {
            for now in 100..120 {
                scan(events, now, trigger);
            }
            layers(io, poll, &[1], &[0, 1]);
            for now in 220..240 {
                scan(events, now, trigger);
            }
            keyboard_reports(io, poll, &[(0, B), (0, 0)]);
            layers(io, poll, &[], &[0, 1]);
        },
    );
}

#[test]
fn injected_shift_controls_new_physical_lookups_without_remapping_held_keys() {
    let mut keys = [0; 82];
    keys[0] = TRIGGER;
    keys[1] = Key::A as u16;
    keys[81] = Key::B as u16;
    run(
        "3 68 43 2 0 100 4 68 43",
        &keys,
        |io, events, poll, trigger| {
            for now in 100..120 {
                scan(events, now, trigger);
            }
            layers(io, poll, &[1], &[0, 1]);
            scan(events, 120, trigger | 2);
            keyboard_reports(io, poll, &[(0, B)]);
            for now in 220..240 {
                scan(events, now, trigger | 2);
            }
            layers(io, poll, &[0], &[0]);
            scan(events, 240, 0);
            scan(events, 241, 0);
            scan(events, 242, 2);
            scan(events, 243, 0);
            scan(events, 244, 0);
            keyboard_reports(io, poll, &[(0, 0), (0, A), (0, 0)]);
        },
    );
}

#[test]
fn layer_tap_forces_a_hidden_keyboard_group_even_when_the_layer_is_already_active() {
    run(
        "9 6 5 5 68 0 7 5",
        &[TRIGGER],
        |io, events, poll, trigger| {
            for now in 100..120 {
                scan(events, now, trigger);
            }
            keyboard_reports(io, poll, &[(0, B), (0, 0)]);
            layers(io, poll, &[], &[0]);
        },
    );
}

#[test]
fn factory_layers_extend_the_custom_limit_by_two() {
    session(|io, events, poll| {
        request(io, poll, "keymap.onlyCustom 0\n");
        request(io, poll, "macros.map 5 68 10 5 68 95 5 68 12 5 68 54 0 0\n");
        request(io, poll, "macros.trigger 0\n");
        for now in 100..120 {
            scan(events, now, 0);
        }
        layers(io, poll, &[10, 11], &[11]);
    });
}

#[test]
fn only_physical_layer_holds_restore_on_the_scan_after_an_injected_release() {
    for oneshot in [false, true] {
        for focus in [false, true] {
            session(|io, events, poll| {
                let mut keys = [0; 82];
                keys[0] = if oneshot { 0xc00a } else { 0x442b };
                keys[81] = TRIGGER;
                map_keys(io, poll, &keys);
                request(io, poll, "macros.map 4 68 43 2 0 100 0 0\n");
                scan(events, 100, 1);
                layers(io, poll, &[1], &[0, 1]);
                if focus {
                    request(io, poll, "macros.trigger 0\n");
                }
                let bits = if focus { 1 } else { 3 };
                for now in 101..120 {
                    scan(events, now, bits);
                }
                layers(io, poll, &[0], &[0]);
                for now in 220..240 {
                    scan(events, now, bits);
                }
                if oneshot {
                    layers(io, poll, &[], &[0]);
                } else {
                    layers(io, poll, &[1], &[0, 1]);
                }
                scan(events, 400, 0);
                scan(events, 401, 0);
                layers(io, poll, if oneshot { &[] } else { &[0] }, &[0]);
            });
        }
    }
}

#[test]
fn interrupting_a_parent_wait_rolls_back_only_the_outstanding_child_shift() {
    for reset in [false, true] {
        run(
            "9 3 68 86 3 68 3 3 210 93 2 0 100 4 68 43 8 5 0 9 3 68 43",
            &[TRIGGER],
            |io, events, poll, trigger| {
                for now in 100..120 {
                    scan(events, now, trigger);
                }
                layers(io, poll, &[2, 3, 1], &[1, 2, 3]);
                if reset {
                    io.event(super::Event::Reset);
                    poll();
                    super::super::mount(io, poll);
                    super::super::release_reports(io);
                } else {
                    request(io, poll, "macros.map 8 4 0 0\n");
                }
                scan(events, 120, trigger);
                layers(io, poll, &[3], &[2, 3]);
                for now in 220..240 {
                    scan(events, now, 0);
                }
                layers(io, poll, &[], &[2, 3]);
            },
        );
    }
}

#[test]
fn replacement_restores_a_held_layer_even_without_a_published_keyboard_report() {
    session(|io, events, poll| {
        map_keys(io, poll, &[0x442b]);
        request(io, poll, "macros.map 9 4 68 43 2 0 100 0 0\n");
        scan(events, 100, 1);
        layers(io, poll, &[1], &[0, 1]);
        request(io, poll, "macros.trigger 0\n");
        for now in 101..120 {
            scan(events, now, 1);
        }
        layers(io, poll, &[0], &[0]);
        request(io, poll, "macros.map 8 4 0 0\n");
        scan(events, 120, 1);
        layers(io, poll, &[1], &[0, 1]);
        scan(events, 121, 0);
        scan(events, 122, 0);
        layers(io, poll, &[0], &[0]);
    });
}

#[test]
fn replacing_waiting_steps_unwinds_relative_actions_without_reversing_moves() {
    for (program, before, during, changes, after) in [
        ("3 68 76", &[1][..], &[0, 1][..], &[0][..], &[0][..]),
        (
            "3 68 5 3 68 2 3 68 75 3 68 75",
            &[5, 2, 5, 0],
            &[0],
            &[5, 2],
            &[0, 2, 5],
        ),
        (
            "3 68 5 3 68 75 3 68 76 3 68 87",
            &[5, 0, 1, 3],
            &[3],
            &[],
            &[3],
        ),
        ("3 68 5 3 68 75 4 68 75", &[5, 0, 1], &[0, 1], &[], &[0, 1]),
    ] {
        run(
            &format!("9 {program} 2 0 100 8 5"),
            &[TRIGGER],
            |io, events, poll, trigger| {
                for now in 100..120 {
                    scan(events, now, trigger);
                }
                layers(io, poll, before, during);
                request(io, poll, "macros.map 8 4 0 0\n");
                scan(events, 120, trigger);
                layers(io, poll, changes, after);
            },
        );
    }
}

#[test]
fn layer_notifications_precede_the_keyboard_group_forced_by_the_same_edge() {
    run(
        "9 6 5 5 68 43 7 5 11",
        &[TRIGGER],
        |io, events, poll, trigger| {
            for now in 100..120 {
                scan(events, now, trigger);
            }
            poll();
            lens(io, 2, 1);
            poll();
            let mut pressed = [0; 30];
            pressed[0] = 1;
            pressed[2] = B;
            assert_eq!(io.recv(0x83).unwrap(), pressed);
            poll();
            lens(io, 2, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        },
    );
}

#[test]
fn hidden_layer_changes_refresh_the_colour_map_including_a_repeated_move() {
    run(
        "9 3 68 85 2 0 100 3 68 85 2 0 100 3 68 84",
        &[TRIGGER],
        |io, events, poll, trigger| {
            request(io, poll, &format!("colormap.map {}1 1\n", "0 ".repeat(354)));
            request(io, poll, "palette 11 12 13 14 21 22 23 24\n");
            assert_eq!(request(io, poll, "led.at 0\n"), b"11 12 13 ");
            for start in [100, 220] {
                for now in start..start + 10 {
                    scan(events, now, trigger);
                }
                assert_eq!(request(io, poll, "led.at 0\n"), b"21 22 23 ");
                layers(io, poll, &[1], &[1]);
                request(io, poll, "led.at 0 9 8 7\n");
                assert_eq!(request(io, poll, "led.at 0\n"), b"9 8 7 ");
            }
            for now in 340..350 {
                scan(events, now, trigger);
            }
            assert_eq!(request(io, poll, "led.at 0\n"), b"11 12 13 ");
            layers(io, poll, &[0], &[0]);
        },
    );
}

#[test]
fn stalled_layer_taps_resume_in_order_after_an_older_physical_notification() {
    session(|io, events, poll| {
        map_keys(io, poll, &[0x4402]);
        request(
            io,
            poll,
            &format!("macros.map 9 {}0 0\n", "6 5 5 68 43 7 5 11 ".repeat(20)),
        );
        io.limit_in(0x83, 0);
        scan(events, 90, 1);
        scan(events, 91, 0);
        request(io, poll, "macros.trigger 0\n");
        for now in 100..300 {
            scan(events, now, 0);
            poll();
        }
        assert_eq!(request(io, poll, "macros.memory\n"), b"2048 ");
        io.limit_in(0x83, 1);
        let mut packets = Vec::new();
        for now in 300..600 {
            scan(events, now, 0);
            poll();
            if let Some(bytes) = io.recv(0x83) {
                packets.push(bytes);
            }
        }
        let layer = |id| {
            let mut r = vec![0; 64];
            r[..4].copy_from_slice(&[5, 0xaa, 2, id]);
            r
        };
        let keys = |bits| {
            let mut r = vec![0; 30];
            r[0] = 1;
            r[2] = bits;
            r
        };
        assert_eq!(packets.len(), 81);
        assert_eq!(packets[0], layer(2));
        for group in packets[1..].as_chunks::<4>().0 {
            assert_eq!(group, &[layer(1), keys(B), layer(2), keys(0)]);
        }
        layers(io, poll, &[], &[0, 2]);
    });
}
