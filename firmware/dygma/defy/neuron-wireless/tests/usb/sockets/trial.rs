use super::{staggered_keys, staggered_session};
use crate::{Event, address_and_configure, request};
use hid_reports::Key;
use keyboard_engine::layout::default_code;

#[test]
fn volatile_restore_and_wired_typing() {
    staggered_session(|io, _, _, halves, poll| {
        let mut map = vec!["0".to_owned(); 800];
        let keys = [(true, Key::Z), (false, Key::A)].map(|(right, key)| {
            let index = (16..64)
                .find(|&i| {
                    (i % 16 >= 8) == right && default_code(i) != 0 && default_code(i) != key as u16
                })
                .unwrap();
            map[index] = (key as u16).to_string();
            let mut rows = [0; 5];
            rows[index / 16] = 1 << if right { 15 - index % 16 } else { index % 16 };
            (rows, key as usize)
        });
        let layout = map.join(" ");
        request(io, poll, &format!("keymap.custom {layout}\n"));
        request(io, poll, "auto_shift.enabled 1\n");
        io.event(Event::Reset);
        address_and_configure(io, poll);
        assert_eq!(
            request(io, poll, "keymap.custom\n"),
            format!("{layout} ").as_bytes()
        );
        assert_eq!(request(io, poll, "auto_shift.enabled\n"), b"1 ");
        for (side, (rows, usage)) in keys.iter().enumerate() {
            let mut hands = [[0; 5]; 2];
            hands[side] = *rows;
            staggered_keys(halves, poll, &[&hands[0]], &[&hands[1]], side);
            assert!(io.recv(0x81).is_none());
            staggered_keys(halves, poll, &[&[0; 5]], &[&[0; 5]], side);
            let mut report = [0; 30];
            report[0] = 1;
            report[2 + usage / 8] = 1 << (usage % 8);
            assert!(io.recv(0x81).as_deref() == Some(&report[..]));
            report[2 + usage / 8] = 0;
            assert!(io.recv(0x81).as_deref() == Some(&report[..]));
        }
        request(io, poll, "auto_shift.enabled 0\n");
        for late in 0..2 {
            for release in 0..2 {
                let mut held = [false; 2];
                for side in [late, 1 - late, release, 1 - release] {
                    held[side] = !held[side];
                    let rows = |i: usize| if held[i] { &keys[i].0[..] } else { &[0; 5][..] };
                    staggered_keys(halves, poll, &[rows(0)], &[rows(1)], late);
                    let mut expected = [0; 30];
                    expected[0] = 1;
                    for (i, (_, usage)) in keys.iter().enumerate() {
                        if held[i] {
                            expected[2 + usage / 8] |= 1 << (usage % 8);
                        }
                    }
                    assert!(
                        io.recv(0x81).as_deref() == Some(&expected[..]),
                        "wrong keyboard report"
                    );
                    assert!(io.recv(0x81).is_none());
                }
            }
        }
    });
}
