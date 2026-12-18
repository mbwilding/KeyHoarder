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
fn sockets_rearm_every_32_bytes_in_ready_table_bursts() {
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
            for packet in write.as_bytes().chunks(64) {
                io.send(1, packet);
            }
            io.send(1, format!("{name}\n").as_bytes());
            let before_newline = (write.len() - 1).div_ceil(32);
            for _ in 0..=before_newline {
                assert!(turn());
                assert_eq!(io.recv(0x82), None, "early {name} acknowledgement");
            }
            let expected = if name == "led.theme" {
                let mut theme = values.into_bytes();
                theme.copy_within(69 * 12..103 * 12, 35 * 12);
                theme.copy_within(177 * 12..178 * 12, 0);
                theme.copy_within(0..12, 176 * 12);
                theme.splice(175 * 12..176 * 12, b"0 0 0 ".iter().copied());
                theme
            } else {
                values.into_bytes()
            };
            let response = [expected.as_slice(), END].concat();
            let zlp = response.len().is_multiple_of(64).then_some(&[][..]);
            assert!(turn());
            assert_eq!(io.recv(0x82).as_deref(), Some(END), "{name}");
            if name == "superkeys.map" {
                // The last role in the generated keymap is at position 634.
                for _ in 1..635usize.div_ceil(8) {
                    assert!(turn());
                    assert_eq!(io.recv(0x82), None, "readback during remap");
                }
            }
            assert!(turn());
            assert_eq!(io.recv(0x82), None, "early {name} readback");
            for expected in response.chunks(64).chain(zlp) {
                assert!(turn());
                assert_eq!(io.recv(0x82).as_deref(), Some(expected), "{name}");
                assert_eq!(io.recv(0x82), None, "multiple {name} packets in one poll");
            }
            assert!(!turn());
            assert_eq!(io.recv(0x82), None);
        }
    });
}

#[test]
fn reset_before_the_first_table_packet_drops_the_reply_and_trailing_command() {
    with_turns(|io, _, turn| {
        io.send(1, b"keymap.default\nmouse.speed 3\n");
        assert!(turn());
        assert_eq!(io.recv(0x82), None);
        io.event(Event::Reset);
        address_and_configure(io, &mut || assert!((0..32).any(|_| !turn())));
        assert_eq!(io.recv(0x82), None);
        io.send(1, b"mouse.speed\n");
        assert!(turn());
        assert_eq!(io.recv(0x82).unwrap(), b"1 \r\n.\r\n");
        assert!(!turn());
        assert_eq!(io.recv(0x82), None);
    });
}

#[test]
fn split_number_and_following_command_only_finish_in_the_same_usb_session() {
    for reset in [false, true] {
        with_turns(|io, _, turn| {
            let values = "10 111 101 100 123 111 101 10 11 22 33 4 ";
            let packet = format!("palette {values}\nmouse.speed 3\n");
            assert_eq!(packet.len(), 64);
            assert_eq!(&packet[31..34], "101");
            io.send(1, packet.as_bytes());
            assert!(turn());
            assert_eq!(io.recv(0x82), None);
            if !reset {
                for _ in 0..2 {
                    assert!(turn());
                    assert_eq!(io.recv(0x82).as_deref(), Some(END));
                    assert_eq!(io.recv(0x82), None);
                }
            }
            let mut poll = || assert!((0..32).any(|_| !turn()));
            if reset {
                io.event(Event::Reset);
                address_and_configure(io, &mut poll);
                assert_eq!(io.recv(0x82), None);
            }
            let expected = if reset {
                "0 ".repeat(64)
            } else {
                format!("{values}{}", "0 ".repeat(52))
            };
            assert_eq!(request(io, &mut poll, "palette\n"), expected.as_bytes());
            assert_eq!(
                request(io, &mut poll, "mouse.speed\n"),
                if reset { b"1 " } else { b"3 " }
            );
        });
    }
}

#[test]
fn rejected_binary_upload_yields_without_treating_payload_as_commands() {
    with_turns(|io, _, turn| {
        let mut upload = b"upgrade.keyscanner.sendWrite ".to_vec();
        upload.extend_from_slice(&0x2000u32.to_le_bytes());
        upload.extend_from_slice(&256u32.to_le_bytes());
        let end = upload.len() + 256 + 4;
        upload.extend_from_slice(&b"\nmouse.speed 99\n".repeat(16));
        upload.resize(end, b'\n');
        upload.extend_from_slice(b"mouse.speed\n");
        for packet in upload.chunks(64) {
            io.send(1, packet);
        }
        for _ in 1..end.div_ceil(32) {
            assert!(turn());
            assert_eq!(io.recv(0x82), None);
        }
        assert!(turn());
        assert_eq!(io.recv(0x82).unwrap(), b"false \r\n.\r\n");
        assert_eq!(io.recv(0x82), None);
        assert!(turn());
        assert_eq!(io.recv(0x82).unwrap(), b"1 \r\n.\r\n");
        assert!(!turn());
        assert_eq!(io.recv(0x82), None);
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

fn dense_layout(io: &crate::Io, poll: &mut dyn FnMut()) {
    let mut keys = String::new();
    for usage in 4..84 {
        write!(keys, "{usage} ").unwrap();
    }
    keys.push_str(&"0 ".repeat(720));
    request(io, poll, &format!("keymap.custom {keys}\n"));
    request(io, poll, "keymap.onlyCustom 1\n");
}

fn transfer_colours(io: &crate::Io, write: &str, response: &[u8], mut type_packet: impl FnMut()) {
    for chunk in write.as_bytes().chunks(64) {
        io.send(1, chunk);
        type_packet();
    }
    assert_eq!(io.recv(0x82).unwrap(), END);
    io.limit_in(0x82, 1);
    io.send(1, b"colormap.map\n");
    for chunk in response.chunks(64) {
        type_packet();
        assert_eq!(io.recv(0x82).unwrap(), chunk);
    }
    assert_eq!(io.recv(0x82), None);
}

fn lens_transfer(bursts_per_drain: usize) {
    use crate::lighting::{lens, map_keys};

    let [layer, base] = [(2, 1), (2, 0)];
    let [hold, release] = [(4, 2), (4, 0)];
    let [tap, up] = [(3, 1), (3, 0)];
    let left_first = [layer, base, hold, layer, release, base, tap, up];
    let right_first = [hold, release, layer, tap, base, up, layer, base];
    staggered_session(|io, _, _, halves, poll| {
        let mut keys = [u16::MAX; 160];
        keys[0] = 17451;
        keys[14] = 54113;
        keys[15] = 54114;
        map_keys(io, poll, &keys);
        let values = table("colormap.map");
        let write = format!("colormap.map {values}\n");
        let response = [values.as_bytes(), END].concat();
        let grant = |poll: &mut dyn FnMut()| {
            for half in halves {
                half.request.set(Some(vec![2, 1]));
            }
            poll();
        };
        grant(poll);
        let mut count = 0;
        let mut expected = Vec::new();
        transfer_colours(io, &write, &response, || {
            let late = count % 2;
            let down = &[1, 0, 0, 0, 0];
            let second = &[2, 0, 0, 0, 0];
            if bursts_per_drain > 1 {
                io.limit_in(0x83, 0);
            }
            super::send_granted_keys(
                halves,
                poll,
                &[down, UP, second, UP],
                &[down, UP, down, UP],
                late,
            );
            let burst = [left_first, right_first][late];
            if expected.len() == 16 {
                // Keep the pending report and the last event per kind at overflow.
                expected.truncate(1);
                expected.extend([[release, up, base], [base, up, release]][late]);
                expected.extend_from_slice(&burst[2..]);
            } else {
                expected.extend(burst);
            }
            count += 1;
            if bursts_per_drain > 1 {
                assert_eq!(io.recv(0x83), None);
                if count.is_multiple_of(bursts_per_drain) {
                    io.limit_in(0x83, 1);
                }
            }
            if count.is_multiple_of(bursts_per_drain) {
                for (kind, value) in expected.drain(..) {
                    poll();
                    lens(io, kind, value);
                }
                poll();
            }
            assert_eq!(io.recv(0x83), None);
            if count < 168 {
                grant(poll);
            }
        });
        assert_eq!(count, 168);
        assert!(expected.is_empty());
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn lens_bursts_survive_staggered_keys_and_colour_table_traffic() {
    lens_transfer(1);
    lens_transfer(2);
}

#[test]
fn lens_overflow_coalesces_queued_edges_without_stalling_colour_tables() {
    lens_transfer(3);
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
    let write = format!("colormap.map {values}\n");
    let response = [values.as_bytes(), END].concat();
    let packets = write.as_bytes().chunks(64).len() + response.chunks(64).len();
    assert!(packets.is_multiple_of(2));
    let taps = "8 100 ".repeat(packets / 2);
    request(io, poll, &format!("macros.map {taps}6 100 2 255 255 0 0\n"));
    request(io, poll, "macros.trigger 0\n");

    let mut down = false;
    let mut now = 0;
    transfer_colours(io, &write, &response, || {
        now += 1;
        service(now);
        events.tick(now);
        let rows: &[u8] = if down { UP } else { &[255; 5] };
        staggered_keys(halves, poll, &[rows], &[rows], usize::from(down));
        dense_report(io, down, down, !down);
        dense_report(io, true, false, !down);
        down = !down;
        dense_report(io, down, down, down);
        assert_eq!(io.recv(0x83), None);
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
        let response = [values.as_bytes(), END].concat();
        let packets = response.chunks(64);
        assert!(packets.len().is_multiple_of(4));
        let taps = "8 100 ".repeat(packets.len() / 4);
        request(io, usb, &format!("macros.map {taps}0\n"));
        request(io, usb, "macros.trigger 0\n");
        io.limit_in(0x82, 1);
        io.send(1, b"colormap.map\n");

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
        for (index, packet) in packets.enumerate() {
            turn.set(Some(index));
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            assert!(turn.get().is_none());
            assert!(ready.0.load(Ordering::Relaxed));
            for half in &halves {
                assert!(half.request.take().is_none());
                assert_eq!(*half.armed.borrow(), [2, 0x80]);
            }
            usb();
            assert_eq!(io.recv(0x82).unwrap(), packet);
            if index % 2 == 1 {
                let pressed = index % 4 == 1;
                dense_report(io, !pressed, !pressed, pressed);
            } else if index != 0 {
                let pressed = index % 4 == 2;
                dense_report(io, !pressed, pressed, pressed);
                dense_report(io, pressed, pressed, pressed);
            }
            assert_eq!(io.recv(0x83), None);
        }
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ready.0.load(Ordering::Relaxed));
        usb();
        dense_report(io, true, false, false);
        dense_report(io, false, false, false);
        assert_eq!(io.recv(0x83), None);
        assert_eq!(io.recv(0x82), None);
    });
}

#[test]
fn superkey_holds_and_cross_hand_combos_survive_colour_map_transfers() {
    staggered_session(|io, events, _, halves, poll| {
        request(io, poll, "superkeys.map 100 101 1 1 1 0\n");
        request(io, poll, "superkeys.holdstart 0\n");
        let keys = format!("53980 {}", "4 ".repeat(799));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "keymap.onlyCustom 1\n");
        request(io, poll, "combos.idleTime 0\n");
        let combos = format!("1 1 15 255 255 255 255 0 1 102 {}", "0 ".repeat(279));
        request(io, poll, &format!("combos.map {combos}\n"));

        let mut now = 0;
        let values = table("colormap.map");
        let write = format!("colormap.map {values}\n");
        let response = [values.as_bytes(), END].concat();
        transfer_colours(io, &write, &response, || {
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
                0 => &[],
                1 => &[hold, hold | combo],
                2 => &[hold],
                _ => &[0],
            };
            for &bits in expected {
                report[2 + 101 / 8] = bits;
                assert_eq!(io.recv(0x83).unwrap(), report);
            }
            assert_eq!(io.recv(0x83), None);
        });
        assert_eq!(now, 168);
    });
}

#[test]
fn persistence_keeps_the_inflight_image_stable_during_usb_reset_and_dense_typing() {
    use defy_core::focus::image::{
        self,
        writer::{Completion, Failure, Step},
    };
    for outcome in [Some(Completion::Success), Some(Completion::Rejected), None] {
        let reject = outcome == Some(Completion::Rejected);
        let (mut writer, mut pages) = crate::persistence::start();
        for &byte in b"led.brightness 62\n" {
            let _ = writer.focus.push(byte);
        }
        assert_eq!(writer.poll(0, &pages), Step::Wait(1001));
        assert!(writer.split_active().is_none());
        let ticket = (1001..1200)
            .find_map(|now| match writer.poll(now, &pages) {
                Step::Progress => None,
                Step::Erase { ticket } => Some(ticket),
                step => panic!("{step:?}"),
            })
            .unwrap();
        let (focus, transfer) = writer.split_active().unwrap();
        super::staggered_with_focus(Some(focus), |io, events, _, halves, poll| {
            io.limit_in(0x82, 0);
            io.limit_in(0x83, 0);
            io.send(1, b"led.brightness 94\n");
            staggered_keys(halves, poll, &[P], &[CTRL], usize::from(reject));
            staggered_keys(halves, poll, &[UP], &[UP], usize::from(!reject));
            assert!(io.recv(0x82).is_none() && io.recv(0x83).is_none());
            io.event(Event::Reset);
            io.limit_in(0x82, 256);
            io.limit_in(0x83, 16);
            address_and_configure(io, poll);
            assert_eq!(request(io, poll, "led.brightness\n"), b"94 ");
            if !reject {
                pages.fill(0xff);
            }
            if let Some(result) = outcome {
                assert!(transfer.complete(1200, ticket, result));
            }
            let mut writes = 0;
            let mut retries = 0;
            let mut idle = false;
            let turns = dense_transfer(io, events, halves, poll, |index| {
                let now = 1200 + index * 4;
                match transfer.poll(now, &pages) {
                    Step::Erase { ticket } => {
                        retries += 1;
                        pages.fill(0xff);
                        assert!(transfer.complete(now, ticket, Completion::Success));
                    }
                    Step::Program {
                        ticket,
                        offset,
                        bytes,
                    } => {
                        writes += 1;
                        pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                        assert!(transfer.complete(now, ticket, Completion::Success));
                    }
                    Step::Progress | Step::Wait(_) => (),
                    Step::Idle => idle = true,
                    Step::Fault(Failure::Timeout) if outcome.is_none() => (),
                    _ => panic!("unexpected storage state"),
                }
            });
            assert_eq!(turns, 168);
            assert_eq!(idle, outcome.is_some());
            assert_eq!(writes, if idle { 33 } else { 0 });
            assert_eq!(retries, usize::from(reject));
        });
        assert!(writer.split_active().is_none());
        if outcome.is_none() {
            assert!(!writer.complete(2000, ticket, Completion::Success));
            writer.request_reset();
            assert_eq!(writer.poll(2000, &pages), Step::Fault(Failure::Timeout));
            assert!(image::restore(&pages).is_err());
            continue;
        }
        let mut old = image::restore(&pages).unwrap();
        crate::session_with(Some(&mut old), |io, _, poll| {
            assert_eq!(request(io, poll, "led.brightness\n"), b"62 ");
            assert_eq!(
                request(io, poll, "colormap.map\n"),
                "0 ".repeat(1780).as_bytes()
            );
        });
        let mut boot = crate::persistence::reboot(writer, pages);
        crate::session_with(Some(&mut boot), |io, _, poll| {
            assert_eq!(request(io, poll, "led.brightness\n"), b"94 ");
            assert_eq!(
                request(io, poll, "colormap.map\n"),
                table("colormap.map").as_bytes()
            );
        });
    }
}

#[test]
fn reset_at_each_dense_alias_batch_preserves_the_completed_map_on_both_sockets() {
    let mut keys = String::new();
    for index in 0..800 {
        write!(keys, "{} ", 53980 + index % 70).unwrap();
    }
    let mut rows = String::new();
    for tap in 4..74 {
        write!(rows, "{tap} 224 1 1 1 1 ").unwrap();
    }
    let command = format!("superkeys.map {rows}\n");
    for (batch, reconnect) in (0..=9).flat_map(|batch| [(batch, false), (batch, true)]) {
        let (mut writer, pages) = crate::persistence::start();
        super::bursts::with_focus_turns(Some(&mut writer.focus), |io, _, turn| {
            let mut poll = || assert!((0..256).any(|_| !turn()));
            request(io, &mut poll, &format!("keymap.custom {keys}\n"));
            if batch == 0 {
                io.limit_in(0x82, 0);
            }
            for packet in command.as_bytes().chunks(64) {
                io.send(1, packet);
            }
            for _ in 0..=(command.len() - 1).div_ceil(32) {
                assert!(turn());
                assert_eq!(io.recv(0x82), None);
            }
            turn();
            if batch == 0 {
                assert_eq!(io.recv(0x82), None);
            } else {
                assert_eq!(io.recv(0x82).as_deref(), Some(END));
                for _ in 1..(800usize.div_ceil(8) + batch - 1) {
                    assert!(turn());
                    assert_eq!(io.recv(0x82), None);
                }
            }
            io.event(Event::Reset);
            if !reconnect {
                turn();
                return;
            }
            io.limit_in(0x82, 256);
            let mut poll = || assert!((0..256).any(|_| !turn()));
            address_and_configure(io, &mut poll);
            assert_eq!(io.recv(0x82), None);
            assert_eq!(request(io, &mut poll, "keymap.custom\n"), keys.as_bytes());
            let map = request(io, &mut poll, "superkeys.map\n");
            assert!(map.starts_with(rows.as_bytes()));
        });
        let saved = crate::persistence::flush(writer, pages);
        const KEYMAP: usize = 1901;
        for i in 0..800 {
            let at = KEYMAP + i * 2;
            let dual = 0xc015u16 + (i % 70) as u16;
            assert_eq!(
                saved[at..at + 2],
                dual.to_be_bytes(),
                "key {i} after batch {batch}"
            );
        }
        let mut boot = defy_core::focus::image::restore(&saved).unwrap();
        crate::session_with(Some(&mut boot), |io, _, poll| {
            assert_eq!(request(io, poll, "keymap.custom\n"), keys.as_bytes());
            assert!(request(io, poll, "superkeys.map\n").starts_with(rows.as_bytes()));
            request(io, poll, "superkeys.map 5 225 1 1 1 1\n");
            assert_eq!(request(io, poll, "keymap.custom\n"), keys.as_bytes());
        });
    }
}
