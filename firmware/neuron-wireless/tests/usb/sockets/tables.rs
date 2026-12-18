use super::{bursts::with_turns, staggered_keys, staggered_session, typing};
use crate::{Event, address_and_configure, request};
use std::fmt::Write;

const END: &[u8] = b"\r\n.\r\n";
const P: &[u8] = &[0, 4, 0, 0, 0];
const CTRL: &[u8] = &[0, 0, 0, 0, 1];
const UP: &[u8] = &[0; 5];

fn table(name: &str) -> String {
    let (count, min, span) = match name {
        "macros.map" => (2048, 100, 156),
        "keymap.custom" => (800, 10000, 55536),
        "superkeys.map" => (774, 10000, 55536),
        "colormap.map" => (1780, 10, 6),
        "led.theme" => (178 * 3, 100, 156),
        "palette" => return "99 ".repeat(5) + &"255 ".repeat(59),
        "combos.map" => {
            let mut values = "32 ".to_owned();
            for i in 0..32 {
                write!(
                    values,
                    "{} {} 255 255 255 255 0 1 {} ",
                    i % 16,
                    32 + i,
                    4 + i
                )
                .unwrap();
            }
            return values;
        }
        _ => unreachable!(),
    };
    let mut values = String::new();
    for i in 0..count {
        write!(values, "{} ", min + (i * 157) % span).unwrap();
    }
    values
}

#[test]
fn sockets_rearm_between_packets_in_ready_table_bursts() {
    with_turns(|io, _, turn| {
        for name in [
            "macros.map",
            "keymap.custom",
            "superkeys.map",
            "colormap.map",
            "combos.map",
            "palette",
            "led.theme",
        ] {
            let values = table(name);
            let write = format!("{name} {values}\n");
            let packets = write.as_bytes().chunks(64);
            let count = packets.len();
            for packet in packets {
                io.send(1, packet);
            }
            io.send(1, format!("{name}\n").as_bytes());
            for _ in 1..count {
                assert!(turn());
                assert_eq!(io.recv(0x82), None, "early {name} acknowledgement");
            }
            let response = [values.as_bytes(), END].concat();
            let zlp = response.len().is_multiple_of(64).then_some(&[][..]);
            for expected in std::iter::once(END).chain(response.chunks(64)).chain(zlp) {
                let packet = (0..256)
                    .find_map(|_| {
                        let ready = turn();
                        let packet = io.recv(0x82);
                        assert!(ready || packet.is_some(), "{name} stalled");
                        packet
                    })
                    .expect("no CDC packet within 256 polls");
                assert_eq!(packet, expected, "{name}");
                assert_eq!(io.recv(0x82), None, "multiple {name} packets in one poll");
            }
            assert!(!turn());
            assert_eq!(io.recv(0x82), None);
        }
    });
}

#[test]
fn staggered_chords_survive_backpressure_during_maximum_table_readback() {
    staggered_session(|io, _, _, halves, poll| {
        let values = table("macros.map");
        let write = format!("macros.map {values}\n");
        for (i, chunk) in write.as_bytes().chunks(64).enumerate() {
            io.send(1, chunk);
            if i % 2 == 0 {
                staggered_keys(halves, poll, &[P], &[CTRL], 0);
                typing::reports(io, poll, &[(1, 0), (1, 8)]);
            } else {
                staggered_keys(halves, poll, &[UP], &[UP], 1);
                typing::reports(io, poll, &[(1, 0), (0, 0)]);
            }
        }
        assert_eq!(io.recv(0x82).unwrap(), END);
        assert_eq!(io.recv(0x82), None);
        io.limit_in(0x82, 1);
        io.send(1, b"macros.map\n");
        poll();
        let expected = [values.as_bytes(), END].concat();
        for (i, chunk) in expected.chunks(64).enumerate() {
            io.limit_in(0x83, 0);
            if i % 2 == 0 {
                staggered_keys(halves, poll, &[UP], &[UP], 1);
            } else {
                staggered_keys(halves, poll, &[P], &[CTRL], 0);
            }
            assert_eq!(io.recv(0x83), None);
            io.limit_in(0x83, 2);
            let state = if i % 2 == 0 { (0, 0) } else { (1, 8) };
            typing::reports(io, poll, &[(1, 0), state]);
            assert_eq!(io.recv(0x82).unwrap(), chunk);
            poll();
        }
        assert_eq!(io.recv(0x82), None);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn interrupted_table_io_leaves_no_partial_edits_or_stale_replies() {
    staggered_session(|io, _, _, halves, poll| {
        let values = table("keymap.custom");
        request(io, poll, &format!("keymap.custom {values}\n"));
        for reading in [false, true] {
            if reading {
                io.limit_in(0x82, 1);
                io.send(1, b"keymap.custom\n");
                poll();
                assert_eq!(io.recv(0x82).unwrap(), values.as_bytes()[..64]);
                io.limit_in(0x82, 0);
            } else {
                let incomplete = format!("keymap.custom {}", "12345 ".repeat(799));
                for chunk in incomplete.as_bytes().chunks(64) {
                    io.send(1, chunk);
                    poll();
                }
            }
            staggered_keys(halves, poll, &[P], &[CTRL], 0);
            typing::reports(io, poll, &[(1, 0), (1, 8)]);
            io.event(Event::Reset);
            poll();
            staggered_keys(halves, poll, &[UP], &[UP], 1);
            address_and_configure(io, poll);
            assert_eq!(request(io, poll, "keymap.custom\n"), values.as_bytes());
            staggered_keys(halves, poll, &[P, UP], &[UP], 1);
            typing::reports(io, poll, &[(0, 8), (0, 0)]);
        }
    });
}

#[test]
fn invalid_last_field_cannot_commit_a_partial_upload() {
    crate::session(|io, _, poll| {
        for (name, count, bad) in [
            ("macros.map", 2048, 256),
            ("led.theme", 534, 256),
            ("colormap.map", 1780, 16),
            ("palette", 64, 256),
            ("keymap.custom", 800, 65536),
            ("superkeys.map", 774, 65536),
        ] {
            let query = format!("{name}\n");
            let original = request(io, poll, &query);
            let invalid = format!("{name} {}{bad}\n", "3 ".repeat(count - 1));
            assert_eq!(request(io, poll, &invalid), b"");
            assert_eq!(request(io, poll, &query), original, "{name}");
        }
    });
}

fn dense_report(io: &crate::Io, left: bool, right: bool, tap: bool) {
    let mut expected = [0; 30];
    expected[0] = 1;
    for position in 0..80 {
        if [left, right][position % 16 / 8] {
            let usage = 4 + position;
            expected[2 + usage / 8] |= 1 << (usage % 8);
        }
    }
    if tap {
        expected[2 + 100 / 8] |= 1 << (100 % 8);
    }
    assert_eq!(io.recv(0x83).unwrap(), expected);
}

#[test]
fn dense_typing_and_macro_taps_survive_large_table_transfers() {
    staggered_session(|io, events, _, halves, poll| {
        let mut keys = String::new();
        for usage in 4..84 {
            write!(keys, "{usage} ").unwrap();
        }
        keys.push_str(&"0 ".repeat(720));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "keymap.onlyCustom 1\n");
        let values = table("colormap.map");
        let write = format!("colormap.map {values}\n");
        let response = [values.as_bytes(), END].concat();
        let packets = write.as_bytes().chunks(64).len() + response.chunks(64).len();
        assert!(packets.is_multiple_of(2));
        let taps = "8 100 ".repeat(packets / 2);
        request(io, poll, &format!("macros.map {taps}6 100 2 255 255 0 0\n"));
        request(io, poll, "macros.trigger 0\n");

        let mut down = false;
        let mut now = 0;
        let mut type_packet = |poll: &mut dyn FnMut()| {
            now += 1;
            events.tick(now);
            let rows: &[u8] = if down { UP } else { &[255; 5] };
            staggered_keys(halves, poll, &[rows], &[rows], usize::from(down));
            dense_report(io, down, down, !down);
            dense_report(io, true, false, !down);
            down = !down;
            dense_report(io, down, down, down);
            assert_eq!(io.recv(0x83), None);
        };
        for chunk in write.as_bytes().chunks(64) {
            io.send(1, chunk);
            type_packet(poll);
        }
        assert_eq!(io.recv(0x82).unwrap(), END);
        io.limit_in(0x82, 1);
        io.send(1, b"colormap.map\n");
        for chunk in response.chunks(64) {
            type_packet(poll);
            assert_eq!(io.recv(0x82).unwrap(), chunk);
        }
        assert_eq!(io.recv(0x82), None);

        events.tick(now + 1);
        staggered_keys(halves, poll, &[&[255; 5]], &[&[255; 5]], 0);
        dense_report(io, false, false, true);
        dense_report(io, true, false, true);
        dense_report(io, true, true, true);
        let replace = format!("macros.map {}\n", table("macros.map"));
        let chunks = replace.as_bytes().chunks(64);
        let count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            io.send(1, chunk);
            poll();
            events.tick(now + 2 + index as u32);
            staggered_keys(halves, poll, &[&[255; 5]], &[&[255; 5]], index % 2);
            if index + 1 == count {
                dense_report(io, true, true, false);
                assert_eq!(io.recv(0x82).unwrap(), END);
            }
            assert_eq!(io.recv(0x82), None);
            assert_eq!(io.recv(0x83), None);
        }
        staggered_keys(halves, poll, &[UP], &[UP], 1);
        dense_report(io, true, false, false);
        dense_report(io, false, false, false);
        assert_eq!(io.recv(0x83), None);
    });
}
