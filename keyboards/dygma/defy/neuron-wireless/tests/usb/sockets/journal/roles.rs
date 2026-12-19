use super::*;
use std::fmt::Write;

const PUBLISH: u64 = REQUESTS_PER_COPY + 1;
const KEYMAP: usize = 1901;
const ROLES: usize = 84;

fn settings(active: usize, flag: u16) -> ([u8; 8192], String, String) {
    let mut pages = *Journal::factory().selected();
    let mut rows = String::new();
    let mut keys = String::new();
    for i in 0..70 {
        let row = if i < active {
            [flag + 4 + i as u16, 224, 1, 1, 1, 1]
        } else {
            [65535; 6]
        };
        for (j, action) in row.into_iter().enumerate() {
            let at = ROLES + 12 * i + 2 * j;
            pages[at..at + 2].copy_from_slice(&action.to_le_bytes());
            write!(rows, "{action} ").unwrap();
        }
    }
    for i in 0..800 {
        let index = i % 70;
        let id = 53980 + index as u16;
        let code = if index >= active {
            id
        } else {
            0xc015 + index as u16 + if flag != 0 { 128 } else { 0 }
        };
        let at = KEYMAP + 2 * i;
        pages[at..at + 2].copy_from_slice(&code.to_be_bytes());
        write!(keys, "{id} ").unwrap();
    }
    (pages, rows, keys)
}

#[test]
fn interrupted_role_replacement_publishes_the_table_and_all_rewritten_keys_together() {
    let (dense, all, keys) = settings(70, 0);
    let (short, few, _) = settings(10, 0x100);
    for (initial, updated, before, after) in
        [(&dense, &short, &all, &few), (&short, &dense, &few, &all)]
    {
        let command = format!("superkeys.map {after}\nled.brightness 99\n");
        for ticket in 1..=2 * PUBLISH {
            for applied in [false, true] {
                let mut journal = Journal::new(*initial).unwrap();
                live(&mut journal, |io, clock, turn| {
                    clock.manual.set(true);
                    clock.markers.set(true);
                    clock.hold.set(Some(ticket));
                    io.limit_in(0x82, 0);
                    for packet in command.as_bytes().chunks(64) {
                        io.send(1, packet);
                    }
                    settle(turn);
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    if applied {
                        clock.apply.set(Some(0..clock.units.get()));
                        settle(turn);
                    }
                    assert_eq!(io.recv(0x82), None);
                    assert!(clock.fault.get().is_none());
                });
                let (expected, rows) = if ticket - 1 + u64::from(applied) >= PUBLISH {
                    (updated, after)
                } else {
                    (initial, before)
                };
                assert!(
                    journal.selected() == expected,
                    "ticket {ticket} applied {applied}"
                );
                live(&mut journal, |io, _, turn| {
                    let mut poll = || settle(turn);
                    assert_eq!(request(io, &mut poll, "keymap.custom\n"), keys.as_bytes());
                    assert!(request(io, &mut poll, "superkeys.map\n").starts_with(rows.as_bytes()));
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == expected);
            }
        }
    }
}
