use super::{Io, Key, keyboard_reports, map_keys, request, scan, session};

const B: u8 = 1 << Key::B as u8;
const TAP_HOLD: u8 = 1;
const PLAIN: u8 = 2;

fn configure(io: &Io, poll: &mut dyn FnMut(), plain: Key) {
    request(io, poll, "multiactions.map 2052 736 1 1 1 1\n");
    map_keys(io, poll, &[53980, plain as u16, Key::C as u16]);
}

#[test]
fn flags_on_a_tap_hold_modifier_hold_survive_a_plain_press() {
    for remaining in [PLAIN, TAP_HOLD] {
        session(|io, events, poll| {
            configure(io, poll, Key::B);
            scan(events, 100, TAP_HOLD);
            scan(events, 351, TAP_HOLD);
            scan(events, 360, TAP_HOLD | PLAIN);
            keyboard_reports(io, poll, &[(5, 0), (5, B)]);
            scan(events, 370, remaining);
            scan(events, 371, remaining);
            keyboard_reports(
                io,
                poll,
                &[(
                    if remaining == TAP_HOLD { 5 } else { 0 },
                    if remaining == TAP_HOLD { 0 } else { B },
                )],
            );
            scan(events, 380, 0);
            scan(events, 381, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}
