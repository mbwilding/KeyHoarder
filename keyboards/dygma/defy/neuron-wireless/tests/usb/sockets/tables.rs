use super::{staggered_keys, staggered_session, typing};
use crate::commands::{
    frames, incoming, post_reads, reply, table_bytes, table_reads, table_writes,
};
use crate::{Event, address_and_configure, request};
use config_protocol::{Request, Table};
use std::fmt::Write;

const P: &[u8] = &[0, 4, 0, 0, 0];
const CTRL: &[u8] = &[0, 0, 0, 0, 1];
const UP: &[u8] = &[0; 5];

fn table(name: &str) -> String {
    let (count, min, span) = match name {
        "macros.map" => (2048, 100, 156),
        "keymap.custom" => (800, 10000, 55536),
        "multiactions.map" => (774, 10000, 55536),
        "colormap.map" => (1780, 10, 6),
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
fn staggered_chords_survive_backpressure_during_maximum_table_readback() {
    staggered_session(|io, _, _, halves, poll| {
        let (table, data) = table_bytes("macros.map", &table("macros.map"));
        let mut ids = Vec::new();
        let mut i = 0;
        for (n, write) in table_writes(table, &data).iter().enumerate() {
            let id = 0x7100 + n as u16;
            ids.push(id);
            for frame in frames(id, write) {
                io.send(0x01, &frame);
                if i % 2 == 0 {
                    staggered_keys(halves, poll, &[P], &[CTRL], 0);
                    typing::reports(io, poll, &[(1, 0), (1, 8)]);
                } else {
                    staggered_keys(halves, poll, &[UP], &[UP], 1);
                    typing::reports(io, poll, &[(1, 0), (0, 0)]);
                }
                i += 1;
            }
        }
        assert_eq!(incoming(io).replies, ids);
        io.limit_in(0x82, 1);
        let expected = post_reads(io, 0x7200, &table_reads(table, &data));
        poll();
        for (i, frame) in expected.iter().enumerate() {
            io.limit_in(0x81, 0);
            if i % 2 == 0 {
                staggered_keys(halves, poll, &[UP], &[UP], 1);
            } else {
                staggered_keys(halves, poll, &[P], &[CTRL], 0);
            }
            assert_eq!(io.recv(0x81), None);
            io.limit_in(0x81, 2);
            let state = if i % 2 == 0 { (0, 0) } else { (1, 8) };
            typing::reports(io, poll, &[(1, 0), state]);
            assert_eq!(io.recv(0x82).unwrap(), frame);
            poll();
        }
        assert_eq!(io.recv(0x82), None);
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn interrupted_table_io_leaves_no_partial_edits_or_stale_replies() {
    staggered_session(|io, _, _, halves, poll| {
        // The first layer keeps its factory keys so that the typed ones are known.
        let values: String = table("keymap.custom")
            .split_ascii_whitespace()
            .enumerate()
            .map(|(i, word)| match i {
                0..80 => format!("{} ", keyboard_engine::layout::default_code(i)),
                _ => format!("{word} "),
            })
            .collect();
        request(io, poll, &format!("keymap.custom {values}\n"));
        let (_, current) = table_bytes("keymap.custom", &values);
        for reading in [false, true] {
            if reading {
                io.limit_in(0x82, 1);
                let reads = table_reads(Table::Keys, &current);
                let expected = post_reads(io, 0x7100, &reads[..1]);
                poll();
                assert_eq!(io.recv(0x82).unwrap(), expected[0]);
                io.limit_in(0x82, 0);
            } else {
                let incomplete = [12345u16.to_le_bytes(); 224].concat();
                let write = Request::WriteTable {
                    table: Table::Keys,
                    offset: 0,
                    data: &incomplete,
                };
                let frames = frames(0x7100, &write);
                for frame in &frames[..frames.len() - 1] {
                    io.send(0x01, frame);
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
    assert_eq!(io.recv(0x81).unwrap(), expected);
}

fn dense_layout(io: &crate::Io, poll: &mut dyn FnMut()) {
    let mut keys = String::new();
    for usage in 4..84 {
        write!(keys, "{usage} ").unwrap();
    }
    keys.push_str(&"0 ".repeat(720));
    request(io, poll, &format!("keymap.custom {keys}\n"));
}

/// Writes and reads back the colour map one frame per typing turn, returning the turn count.
fn transfer_colours(io: &crate::Io, values: &str, mut type_packet: impl FnMut()) -> usize {
    let (table, data) = table_bytes("colormap.map", values);
    let mut turns = 0;
    for (n, write) in table_writes(table, &data).iter().enumerate() {
        let id = 0x7100 + n as u16;
        for frame in frames(id, write) {
            io.send(0x01, &frame);
            type_packet();
            turns += 1;
        }
        assert_eq!(incoming(io).replies, [id]);
    }
    io.limit_in(0x82, 1);
    for frame in post_reads(io, 0x7200, &table_reads(table, &data)) {
        type_packet();
        turns += 1;
        assert_eq!(io.recv(0x82).unwrap(), frame);
    }
    assert_eq!(io.recv(0x82), None);
    turns
}

/// The number of typing turns [`transfer_colours`] takes.
fn colour_turns(values: &str) -> usize {
    let (table, data) = table_bytes("colormap.map", values);
    let writes: usize = table_writes(table, &data)
        .iter()
        .map(|write| frames(0, write).len())
        .sum();
    let reads: usize = table_reads(table, &data)
        .iter()
        .map(|(_, response)| reply(0, response).len())
        .sum();
    writes + reads
}

fn dense_transfer(
    io: &crate::Io,
    events: &crate::Events,
    halves: &[super::Half; 2],
    poll: &mut dyn FnMut(),
    mut service: impl FnMut(u32),
) -> u32 {
    dense_layout(io, poll);
    let values = table("colormap.map");
    let packets = colour_turns(&values);
    assert!(packets.is_multiple_of(2));
    let taps = "8 100 ".repeat(packets / 2);
    request(io, poll, &format!("macros.map {taps}6 100 2 255 255 0 0\n"));
    request(io, poll, "macros.trigger 0\n");

    let mut down = false;
    let mut now = 0;
    transfer_colours(io, &values, || {
        now += 1;
        service(now);
        events.tick(now);
        let rows: &[u8] = if down { UP } else { &[255; 5] };
        staggered_keys(halves, poll, &[rows], &[rows], usize::from(down));
        dense_report(io, down, down, !down);
        dense_report(io, true, false, !down);
        down = !down;
        dense_report(io, down, down, down);
        assert_eq!(io.recv(0x81), None);
    });
    now
}

#[test]
fn dense_typing_and_macro_taps_survive_large_table_transfers() {
    staggered_session(|io, events, _, halves, poll| {
        let now = dense_transfer(io, events, halves, poll, |_| {});
        events.tick(now + 1);
        staggered_keys(halves, poll, &[&[255; 5]], &[&[255; 5]], 0);
        dense_report(io, false, false, true);
        dense_report(io, true, false, true);
        dense_report(io, true, true, true);
        let (table, data) = table_bytes("macros.map", &table("macros.map"));
        let mut index = 0;
        for (n, write) in table_writes(table, &data).iter().enumerate() {
            let id = 0x7100 + n as u16;
            let frames = frames(id, write);
            for (i, frame) in frames.iter().enumerate() {
                io.send(0x01, frame);
                poll();
                events.tick(now + 2 + index as u32);
                staggered_keys(halves, poll, &[&[255; 5]], &[&[255; 5]], index % 2);
                index += 1;
                if i + 1 == frames.len() {
                    if n == 0 {
                        dense_report(io, true, true, false);
                    }
                    assert_eq!(incoming(io).replies, [id]);
                }
                assert_eq!(io.recv(0x82), None);
                assert_eq!(io.recv(0x81), None);
            }
        }
        staggered_keys(halves, poll, &[UP], &[UP], 1);
        dense_report(io, true, false, false);
        dense_report(io, false, false, false);
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn housekeeping_arrivals_rearm_before_usb_and_dispatch_on_the_next_turn() {
    use super::{Bridge, Cell, Context, HAS_KEYS, Half, Port, Waker, pin};
    use std::sync::{Arc, atomic::Ordering};

    crate::session(|io, events, usb| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        for port in [Port::One, Port::Two] {
            typing::connect(&bridge, port, 0);
        }
        dense_layout(io, usb);
        let values = table("colormap.map");
        request(io, usb, &format!("colormap.map {values}\n"));
        let (table, data) = table_bytes("colormap.map", &values);
        let reads = table_reads(table, &data);
        let count: usize = reads.iter().map(|(_, r)| reply(0, r).len()).sum();
        assert!(count.is_multiple_of(4));
        let taps = "8 100 ".repeat(count / 4);
        request(io, usb, &format!("macros.map {taps}0\n"));
        request(io, usb, "macros.trigger 0\n");
        io.limit_in(0x82, 1);
        let packets = post_reads(io, 0x7100, &reads);

        let halves = [Half::default(), Half::default()];
        let ready = Arc::new(crate::Ready::default());
        let waker = Waker::from(ready.clone());
        let mut cx = Context::from_waker(&waker);
        let turn = Cell::new(None::<usize>);
        let now = Cell::new(0);
        let housekeeping = |_: &mut Context<'_>, service: &mut dyn FnMut()| {
            if let Some(index) = turn.take() {
                let arrivals = if index % 4 == 3 {
                    [[2, 8], [8, 2], [5, 5]][index / 4 % 3]
                } else {
                    [0, 0]
                };
                let inject = |checkpoint| {
                    for (side, half) in halves.iter().enumerate() {
                        if arrivals[side] != checkpoint {
                            continue;
                        }
                        assert!(!half.armed.borrow().is_empty());
                        let frame = if index % 2 == 0 {
                            vec![2, 1]
                        } else {
                            let rows = if index % 4 == 1 { &[255; 5] } else { UP };
                            typing::frame([Port::One, Port::Two][side], HAS_KEYS, &[rows])
                        };
                        half.request.set(Some(frame));
                    }
                };
                inject(0);
                if index % 2 == 1 {
                    now.set(now.get() + 1);
                    let mut checkpoint = 0;
                    bridge.tick_with_service(now.get(), [true; 2], &mut || {
                        checkpoint += 1;
                        inject(checkpoint);
                        service();
                        for half in &halves {
                            assert!(half.request.take().is_none());
                            assert_eq!(*half.armed.borrow(), [2, 0x80]);
                        }
                    });
                    assert!(arrivals.iter().all(|&point| point <= checkpoint));
                }
            }
            ready.0.store(false, Ordering::Relaxed);
        };
        let mut sockets =
            pin!(bridge.run_with_housekeeping(&halves[0], &halves[1], || now.get(), housekeeping));
        for (index, packet) in packets.iter().enumerate() {
            turn.set(Some(index));
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            assert!(turn.get().is_none());
            assert!(ready.0.load(Ordering::Relaxed));
            for half in &halves {
                assert!(half.request.take().is_none());
                assert_eq!(*half.armed.borrow(), [2, 0x80]);
            }
            usb();
            assert_eq!(io.recv(0x82).as_deref(), Some(&packet[..]));
            if index % 2 == 1 {
                let pressed = index % 4 == 1;
                dense_report(io, !pressed, !pressed, pressed);
            } else if index != 0 {
                let pressed = index % 4 == 2;
                dense_report(io, !pressed, pressed, pressed);
                dense_report(io, pressed, pressed, pressed);
            }
            assert_eq!(io.recv(0x81), None);
        }
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ready.0.load(Ordering::Relaxed));
        usb();
        dense_report(io, true, false, false);
        dense_report(io, false, false, false);
        assert_eq!(io.recv(0x81), None);
        assert_eq!(io.recv(0x82), None);
    });
}

#[test]
fn multi_action_holds_and_cross_hand_combos_survive_colour_map_transfers() {
    staggered_session(|io, events, _, halves, poll| {
        request(io, poll, "multiactions.map 100 101 1 1 1 0\n");
        request(io, poll, "taphold.hold 0\n");
        let keys = format!("53980 {}", "4 ".repeat(799));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "combos.idleTime 0\n");
        let combos = format!("1 1 15 255 255 255 255 0 1 102 {}", "0 ".repeat(279));
        request(io, poll, &format!("combos.map {combos}\n"));

        let mut now = 0;
        let values = table("colormap.map");
        let turns = transfer_colours(io, &values, || {
            let phase = now % 4;
            let late = (now / 4 % 2) as usize;
            now += 1;
            events.tick(now);
            let left = [[1, 3, 1, 0][phase as usize], 0, 0, 0, 0];
            let right = [u8::from(phase == 1), 0, 0, 0, 0];
            staggered_keys(halves, poll, &[&right], &[&left], late);
            let mut report = [0; 30];
            report[0] = 1;
            let hold = 1 << (101 % 8);
            let combo = 1 << (102 % 8);
            let expected: &[u8] = match phase {
                0 => &[hold],
                1 => &[hold | combo],
                2 => &[hold],
                _ => &[0],
            };
            for &bits in expected {
                report[2 + 101 / 8] = bits;
                assert_eq!(io.recv(0x81).unwrap(), report);
            }
            assert_eq!(io.recv(0x81), None);
        });
        assert_eq!(now as usize, turns);
    });
}
