use super::{staggered_keys, staggered_session};
use crate::{Event, address_and_configure, check_backup, private_export, restore_private};
use hid_reports::Key;
use keyboard_engine::layout::default_code;

#[test]
#[ignore = "requires the local Bazecor export via DYGMA_BACKUP"]
fn volatile_restore_and_wired_typing() {
    let document = private_export();
    staggered_session(|io, _, _, halves, poll| {
        let entries = restore_private(&document, io, poll);
        io.event(Event::Reset);
        address_and_configure(io, poll);
        check_backup(io, poll, &entries, false);
        let value = |cmd: &str| entries.iter().find(|(name, _)| *name == cmd).unwrap().1;
        assert!(value("keymap.onlyCustom") == "1");
        let map = value("keymap.custom")
            .split_ascii_whitespace()
            .map(|s| s.parse::<u16>().unwrap())
            .collect::<Vec<_>>();
        let keys = [true, false].map(|right| {
            let index = (16..64)
                .filter(|&i| {
                    (i % 16 >= 8) == right
                        && (Key::A as u16..=Key::Z as u16).contains(&map[i])
                        && default_code(i) != 0
                })
                .max_by_key(|&i| map[i] != default_code(i))
                .expect("no letter binding on this half");
            let mut rows = [0; 5];
            rows[index / 16] = 1 << if right { 15 - index % 16 } else { index % 16 };
            (rows, map[index] as usize)
        });
        assert!(keys[0].1 != keys[1].1);
        if entries.contains(&("auto_shift.enabled", "1")) {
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
            crate::request(io, poll, "auto_shift.enabled 0\n");
        }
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
