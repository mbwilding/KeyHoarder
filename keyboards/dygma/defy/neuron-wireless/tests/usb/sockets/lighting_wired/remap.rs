use super::{HAS_KEYS, Io, LEFT, RIGHT, UP, master, request, startup_both, typing, with_halves};
use crate::commands::{frames, incoming, post, table_writes};
use crate::lighting::{lens, map_keys};
use config_protocol::{Request, Table};
use hid_reports::Key;
use keyboard_engine::layout::{Action, Layer};

const DOWN: &[u8] = &[1, 0, 0, 0, 0];
const P: u8 = 1 << (Key::P as u8 % 8);
const Q: u8 = 1 << (Key::Q as u8 % 8);
const R: u8 = 1 << (Key::R as u8 % 8);
const S: u8 = 1 << (Key::S as u8 % 8);
const CTRL_P: u16 = 0xc011 + Key::P as u16;
const SHIFT_S: u16 = 0xc111 + Key::S as u16;

fn upload(io: &Io, poll: &mut dyn FnMut(), keys: &[u16; 800]) {
    let mut command = String::from("keymap.custom");
    for key in keys {
        command.push(' ');
        command.push_str(&key.to_string());
    }
    command.push('\n');
    assert!(request(io, poll, &command).is_empty());
}

#[test]
fn held_modifier_and_letter_keep_their_original_release_after_remapping() {
    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[0] = Key::LShift as u16;
        keys[15] = Key::Q as u16;
        map_keys(io, poll, &keys);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(2, 0), (2, Q)]);

        keys[0] = Key::P as u16;
        keys[15] = Key::R as u16;
        upload(io, poll, &keys);
        typing::reports(io, poll, &[]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, Q)]);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(0, P | Q)]);
        master(halves, RIGHT, poll).send_slots(HAS_KEYS, &[UP, DOWN]);
        typing::reports(io, poll, &[(0, P), (0, P | R)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        master(halves, RIGHT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, R), (0, 0)]);
    });
}

#[test]
fn pending_qukey_and_queued_letter_use_new_codes_at_the_original_deadline() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[0] = CTRL_P;
        keys[15] = Key::Q as u16;
        map_keys(io, poll, &keys);
        let tick = |now| {
            ms.set(now);
            bridge.tick(now, [true; 2]);
        };
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        tick(100);
        master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
        keys[0] = SHIFT_S;
        keys[15] = Key::R as u16;
        upload(io, poll, &keys);
        tick(250);
        typing::reports(io, poll, &[]);
        tick(251);
        typing::reports(io, poll, &[(2, 0)]);
        tick(252);
        typing::reports(io, poll, &[(2, R)]);

        keys[0] = Key::P as u16;
        keys[15] = Key::Q as u16;
        upload(io, poll, &keys);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[]);
        tick(253);
        typing::reports(io, poll, &[(0, R)]);
        master(halves, RIGHT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn pending_qukey_reads_the_new_value_at_the_cached_transparent_layer_source() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[0] = CTRL_P;
        keys[80] = Action::Trans.code();
        keys[95] = Key::R as u16;
        map_keys(io, poll, &keys);
        request(io, poll, "layer.activate 1\n");
        lens(io, 2, 1);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[]);

        keys[0] = Key::S as u16;
        keys[80] = Key::Q as u16;
        upload(io, poll, &keys);
        request(io, poll, "layer.activate 1\n");
        ms.set(10);
        bridge.tick(10, [true; 2]);
        typing::reports(io, poll, &[(0, S)]);
        master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
        master(halves, LEFT, poll).send_slots(HAS_KEYS, &[UP, DOWN]);
        typing::reports(io, poll, &[(0, R | S), (0, R), (0, R | S)]);

        request(io, poll, "layer.deactivate 1\n");
        lens(io, 2, 0);
        request(io, poll, "layer.activate 1\n");
        lens(io, 2, 1);
        master(halves, LEFT, poll).send_slots(HAS_KEYS, &[UP, DOWN]);
        typing::reports(io, poll, &[(0, R), (0, R | Q)]);
        master(halves, RIGHT, poll).send(HAS_KEYS, UP);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, Q), (0, 0)]);
    });
}

#[test]
fn replacing_a_held_layer_key_still_deactivates_the_original_layer_on_release() {
    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[0] = Action::MomentaryLayer(Layer::Numpad).code();
        keys[15] = Key::P as u16;
        keys[95] = Key::Q as u16;
        map_keys(io, poll, &keys);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        lens(io, 2, 1);
        keys[0] = Key::S as u16;
        keys[95] = Key::R as u16;
        upload(io, poll, &keys);
        master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(0, R)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        lens(io, 2, 0);
        master(halves, RIGHT, poll).send_slots(HAS_KEYS, &[UP, DOWN]);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(0, 0), (0, P), (0, P | S)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        master(halves, RIGHT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, P), (0, 0)]);
    });
}

#[test]
fn pending_qukey_tap_uses_the_new_mapping_before_the_hold_deadline() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[0] = Key::LShift as u16;
        keys[15] = CTRL_P;
        map_keys(io, poll, &keys);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(2, 0)]);
        keys[15] = SHIFT_S;
        upload(io, poll, &keys);
        ms.set(40);
        bridge.tick(40, [true; 2]);
        typing::reports(io, poll, &[]);
        master(halves, RIGHT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(2, S)]);
        ms.set(41);
        bridge.tick(41, [true; 2]);
        typing::reports(io, poll, &[]);
        ms.set(42);
        bridge.tick(42, [true; 2]);
        typing::reports(io, poll, &[(2, 0)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn switching_to_factory_layers_preserves_held_keys_and_resolves_the_pending_qukey() {
    const LEFT_Q: &[u8] = &[0, 2, 0, 0, 0];
    const RIGHT_P: &[u8] = &[0, 4, 0, 0, 0];
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[17] = CTRL_P;
        keys[29] = Key::S as u16;
        map_keys(io, poll, &keys);
        master(halves, RIGHT, poll).send(HAS_KEYS, RIGHT_P);
        typing::reports(io, poll, &[(0, S)]);
        ms.set(100);
        bridge.tick(100, [true; 2]);
        master(halves, LEFT, poll).send(HAS_KEYS, LEFT_Q);
        typing::reports(io, poll, &[]);
        request(io, poll, "keymap.onlyCustom 0\n");
        ms.set(101);
        bridge.tick(101, [true; 2]);
        typing::reports(io, poll, &[(0, S | Q)]);
        master(halves, RIGHT, poll).send_slots(HAS_KEYS, &[UP, RIGHT_P]);
        typing::reports(io, poll, &[(0, Q), (0, Q | P)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        master(halves, RIGHT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, P), (0, 0)]);
    });
}

#[test]
fn held_macro_key_requires_a_fresh_press_after_a_replacement_with_a_blocked_reply() {
    for (held, other) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for len in [4, 32, 2048] {
            with_halves(|io, bridge, halves, ms, poll| {
                startup_both(halves, poll);
                let mut keys = [0; 16];
                keys[0] = 53852;
                keys[15] = 53852;
                map_keys(io, poll, &keys);
                request(io, poll, "macros.map 6 19 2 3 232 7 19 0 0\n");
                let tick = |poll: &mut dyn FnMut()| {
                    ms.set(ms.get() + 1);
                    bridge.tick(ms.get(), [true; 2]);
                    poll();
                };
                master(halves, held, poll).send(HAS_KEYS, DOWN);
                tick(poll);
                typing::reports(io, poll, &[(0, P)]);
                io.limit_in(0x82, 0);
                let mut map = vec![0; len];
                map[..2].copy_from_slice(&[8, 20]);
                let mut ids = Vec::new();
                for (n, write) in table_writes(Table::Macros, &map).iter().enumerate() {
                    ids.push(0x7100 + n as u16);
                    for frame in frames(0x7100 + n as u16, write) {
                        io.send(0x01, &frame);
                        tick(poll);
                    }
                }
                ids.push(0x7200);
                post(io, 0x7200, &Request::TriggerMacro { id: 0 });
                for _ in 0..5 {
                    tick(poll);
                }
                typing::reports(io, poll, &[(0, 0)]);
                assert_eq!(io.recv(0x82), None);
                io.limit_in(0x82, 64);
                for _ in 0..6 {
                    tick(poll);
                }
                assert_eq!(incoming(io).replies, ids);
                typing::reports(io, poll, &[(0, Q), (0, 0)]);
                for hand in [other, held] {
                    if hand == held {
                        master(halves, hand, poll).send(HAS_KEYS, UP);
                    }
                    master(halves, hand, poll).send_slots(HAS_KEYS, &[DOWN, UP]);
                    for _ in 0..6 {
                        tick(poll);
                    }
                    typing::reports(io, poll, &[(0, Q), (0, 0)]);
                    assert_eq!(io.recv(0x82), None);
                }
            });
        }
    }
}
