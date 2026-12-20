use super::{Io, Key, keyboard_reports, map_keys, request, scan, session};

const B: u8 = 1 << Key::B as u8;
const QUKEY: u8 = 1;
const PLAIN: u8 = 2;

fn configure(io: &Io, poll: &mut dyn FnMut(), plain: Key) {
    request(io, poll, "superkeys.map 2052 736 1 1 1 1\n");
    map_keys(io, poll, &[53980, plain as u16, Key::C as u16]);
}

#[test]
fn flags_on_a_qukey_modifier_hold_survive_a_plain_press() {
    for remaining in [PLAIN, QUKEY] {
        session(|io, events, poll| {
            configure(io, poll, Key::B);
            scan(events, 100, QUKEY);
            scan(events, 351, QUKEY);
            scan(events, 360, QUKEY | PLAIN);
            keyboard_reports(io, poll, &[(5, 0), (5, B)]);
            scan(events, 370, remaining);
            scan(events, 371, remaining);
            keyboard_reports(
                io,
                poll,
                &[(
                    if remaining == QUKEY { 5 } else { 0 },
                    if remaining == QUKEY { 0 } else { B },
                )],
            );
            scan(events, 380, 0);
            scan(events, 381, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}
