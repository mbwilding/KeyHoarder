use super::{HAS_KEYS, Io, LEFT, RIGHT, UP, master, request, startup_both, typing, with_halves};
use crate::commands::{frames, incoming, post, table_writes};
use crate::lighting::{layer_event, map_keys};
use config_protocol::{Request, Table};
use hid_reports::Key;
use keyboard_engine::layout::{Action, Layer};

const DOWN: &[u8] = &[1, 0, 0, 0, 0];
const P: u8 = 1 << (Key::P as u8 % 8);
const Q: u8 = 1 << (Key::Q as u8 % 8);
const R: u8 = 1 << (Key::R as u8 % 8);
const S: u8 = 1 << (Key::S as u8 % 8);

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
fn replacing_a_held_layer_key_still_deactivates_the_original_layer_on_release() {
    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        let mut keys = [0; 800];
        keys[0] = Action::MomentaryLayer(Layer::Numpad).code();
        keys[15] = Key::P as u16;
        keys[95] = Key::Q as u16;
        map_keys(io, poll, &keys);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        layer_event(io, 1);
        keys[0] = Key::S as u16;
        keys[95] = Key::R as u16;
        upload(io, poll, &keys);
        master(halves, RIGHT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(0, R)]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        layer_event(io, 0);
        master(halves, RIGHT, poll).send_slots(HAS_KEYS, &[UP, DOWN]);
        master(halves, LEFT, poll).send(HAS_KEYS, DOWN);
        typing::reports(io, poll, &[(0, 0), (0, P), (0, P | S)]);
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
