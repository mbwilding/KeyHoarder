mod explicit;
mod injected;
mod macro_keys;
mod macro_layers;
mod macro_mouse;
mod nested;
mod oneshot;
mod overlap;
mod remap;
mod tap_hold;

use super::{Event, Events, Io, address_and_configure, request, session};
use dygma_protocol::{Packet, SLOT_SIZE};
use dygma_split_link::Matrix;
use hid_reports::Key;

fn stock_slot(command: u8, payload: &[u8]) -> [u8; SLOT_SIZE] {
    Packet {
        command,
        device: 5,
        more: false,
        payload,
    }
    .to_spi_slot()
    .unwrap()
}

#[test]
fn color_indices_project_to_two_stock_half_layouts() {
    session(|io, _, poll| {
        let keys = "4 ".repeat(800);
        let colors: Vec<u8> = (0..1780).map(|i| (i % 16) as u8).collect();
        let palette: Vec<u8> = (1..=64).collect();
        let fields = |bytes: &[u8]| {
            bytes
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        for line in [
            format!("keymap.custom {keys}\n"),
            format!("colormap.map {}\n", fields(&colors)),
            format!("palette {}\n", fields(&palette)),
        ] {
            assert!(request(io, poll, &line).is_empty());
        }
        for (name, expected) in [("palette", &palette), ("colormap.map", &colors)] {
            assert_eq!(
                request(io, poll, &format!("{name}\n")),
                format!("{} ", fields(expected)).as_bytes()
            );
        }

        // Project the stock sender independently of the runtime codec.
        for (command, start, len) in [(24, 0, 35), (25, 70, 53), (24, 35, 35), (25, 123, 53)] {
            for (layer, row) in colors.as_chunks::<178>().0.iter().enumerate() {
                let mut bytes = vec![layer as u8];
                for pair in row[start..start + len].chunks(2) {
                    bytes.push(pair[0] | pair.get(1).copied().unwrap_or(0) << 4);
                }
                let slot = stock_slot(command, &bytes);
                assert_eq!(
                    &slot[..3],
                    &[command, 5, if command == 24 { 19 } else { 28 }]
                );
                let packet = Packet::from_spi_slot(&slot).unwrap();
                assert_eq!(packet.payload[0], layer as u8);
                let unpacked: Vec<_> = packet.payload[1..]
                    .iter()
                    .flat_map(|&byte| [byte & 15, byte >> 4])
                    .take(len)
                    .collect();
                assert_eq!(unpacked, row[start..start + len]);
                assert_eq!(packet.payload[1] & 15, row[start]);
                assert_eq!(packet.payload.last().unwrap() & 15, row[start + len - 1]);
            }
        }
    });
}

#[test]
fn stock_palette_size_excludes_three_white_channels() {
    let source: Vec<u8> = (1..=64).collect();
    let mut received = [0; 64];
    for (offset, size) in [(0, 24), (6, 24), (12, 16)] {
        let start = offset * 4;
        let mut bytes = vec![offset as u8];
        bytes.extend_from_slice(&source[start..start + size]);
        let mut slot = stock_slot(23, &bytes[..size]);
        // The last copied byte falls outside the declared payload and CRC.
        slot[4 + size] = bytes[size];
        let packet = Packet::from_spi_slot(&slot).unwrap();
        let (&first, body) = packet.payload.split_first().unwrap();
        let base = usize::from(first) * 4;
        received[base..base + body.len()].copy_from_slice(body);
    }
    let missing: Vec<_> = source
        .iter()
        .zip(received)
        .enumerate()
        .filter_map(|(i, (&sent, got))| (sent != got).then_some(i))
        .collect();
    assert_eq!(missing, [5 * 4 + 3, 11 * 4 + 3, 15 * 4 + 3]);
}

pub(super) fn map_keys(io: &Io, poll: &mut dyn FnMut(), keys: &[u16]) {
    let map = keys.iter().map(|key| format!("{key} ")).collect::<String>()
        + &"0 ".repeat(800 - keys.len());
    request(io, poll, &format!("keymap.custom {map}\n"));
}

fn scan(events: &Events, now: u32, bits: u8) {
    let mut matrix = Matrix::default();
    matrix.update(dygma_protocol::Side::Left, [bits, 0, 0, 0, 0]);
    events.tick(now);
    events.scan_rows(matrix.rows(), &mut || {});
}

use crate::ConfigEvent;
pub(super) use crate::commands::layer_event;

#[test]
fn momentary_layer_changes_notify_follow_on_press_and_release() {
    session(|io, events, poll| {
        map_keys(io, poll, &[17451]);
        for (now, layer) in [(1, 1), (2, 0)] {
            scan(events, now, layer);
            let active = request(io, poll, "layer.isActive 1\n");
            assert_eq!(
                active,
                if layer == 1 { "true " } else { "false " }.as_bytes()
            );
            assert_eq!(request(io, poll, "layer.isActive 0\n"), b"true ");
            layer_event(io, layer);
            assert_eq!(io.recv(0x81), None);
        }
    });
}

#[test]
fn layer_edits_notify_follow_in_activation_order() {
    session(|io, _, poll| {
        for (command, layers) in [
            ("layer.activate 5", &[5][..]),
            ("layer.activate 2", &[2]),
            ("layer.activate 5", &[]),
            ("layer.deactivate 5", &[2]),
            ("layer.deactivate 5", &[]),
            ("layer.moveTo 2", &[2]),
            ("layer.moveTo 2", &[2]),
            ("layer.state 0 1 0 1", &[0, 0, 1, 3]),
            ("layer.state 0", &[0, 0]),
            ("settings.defaultLayer 4", &[4]),
        ] {
            assert!(request(io, poll, &format!("{command}\n")).is_empty());
            for &layer in layers {
                layer_event(io, layer);
            }
            assert_eq!(io.recv(0x81), None, "{command}");
        }
        assert_eq!(request(io, poll, "layer.activate 12\n"), b"false ");
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn blocked_writes_do_not_cross_usb_sessions() {
    for suspend in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[17451, 17452]);
            io.limit_in(0x81, 0);
            scan(events, 1, 2);
            poll();
            scan(events, 2, 0);
            scan(events, 3, 1);
            scan(events, 4, 0);
            poll();
            assert_eq!(io.recv(0x81), None);
            io.event(if suspend {
                Event::Suspend
            } else {
                Event::Reset
            });
            poll();
            assert!(!events.online());
            io.limit_in(0x81, 16);
            if suspend {
                io.event(Event::Resume);
                poll();
                super::released(io);
            } else {
                address_and_configure(io, poll);
            }
            scan(events, 200, 0);
            poll();
            assert_eq!(io.recv(0x81), None);
            scan(events, 201, 2);
            scan(events, 202, 0);
            poll();
            assert_eq!(io.recv(0x81), None);
        });
    }
}

#[test]
fn layer_backpressure_preserves_typing_and_converges_on_final_state() {
    session(|io, events, poll| {
        map_keys(io, poll, &[17451, 4]);
        io.limit_in(0x81, 0);
        for now in 0..48 {
            scan(events, now, 1 - (now % 2) as u8);
            poll();
        }
        scan(events, 48, 2);
        scan(events, 49, 0);
        request(io, poll, "layer.moveTo 3\n");
        request(io, poll, "layer.moveTo 1\n");
        assert_eq!(io.recv(0x81), None);
        io.limit_in(0x81, 64);
        poll();
        let mut keys = Vec::new();
        while let Some(packet) = io.recv(0x81) {
            assert_eq!(packet[0], 1, "unexpected HID packet {packet:?}");
            keys.push(packet[2]);
        }
        let mut layer = None;
        for event in crate::commands::incoming(io).events {
            if let ConfigEvent::Layer(value) = event {
                layer = Some(value);
            }
        }
        assert_eq!(keys, [16, 0]);
        assert_eq!(layer, Some(1));
    });
}

#[test]
fn reset_replays_a_missed_layer_and_half_timeout_releases_it() {
    use super::typing::{connect, frame};
    use dygma_neuron_wireless::bridge::Bridge;
    use dygma_split_link::wired::Port;

    session(|io, events, poll| {
        map_keys(io, poll, &[17451]);
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        let left = Port::Two;
        connect(&bridge, left, 0);
        io.limit_in(0x81, 0);
        bridge.transfer(left, 1, &[2, 1]).unwrap();
        let keys = frame(left, dygma_protocol::HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
        bridge.transfer(left, 1, &keys).unwrap();
        poll();
        assert_eq!(io.recv(0x81), None);

        io.event(Event::Reset);
        poll();
        io.limit_in(0x81, 16);
        super::mount(io, poll);
        super::release_reports(io);
        layer_event(io, 1);
        assert_eq!(io.recv(0x81), None);

        bridge.tick(1001, [false; 2]);
        poll();
        layer_event(io, 0);
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn shift_reverses_either_effect_key_once_per_press() {
    session(|io, events, poll| {
        map_keys(io, poll, &[17152, 17153, 225, 229]);
        for (i, (bits, modifier, expected)) in [
            (2, 0, b"8 "),
            (2 | 4, 2, b"0 "),
            (1 | 8, 32, b"8 "),
            (1, 0, b"0 "),
        ]
        .into_iter()
        .enumerate()
        {
            let now = i as u32 * 3;
            scan(events, now, bits);
            scan(events, now + 1, bits);
            scan(events, now + 2, 0);
            assert_eq!(request(io, poll, "led.mode\n"), expected);
            if modifier != 0 {
                for shift in [modifier, 0] {
                    let mut report = [0; 30];
                    report[..2].copy_from_slice(&[1, shift]);
                    assert_eq!(io.recv(0x81).unwrap(), report);
                }
            }
            assert_eq!(io.recv(0x81), None);
        }
        scan(events, 12, 4);
        assert!(request(io, poll, "led.mode n\n").is_empty());
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        assert!(request(io, poll, "led.mode p\n").is_empty());
        assert_eq!(request(io, poll, "led.mode\n"), b"0 ");
        scan(events, 13, 0);
    });
}

#[test]
fn resume_enables_lighting_and_processes_a_pending_effect_once() {
    session(|io, events, poll| {
        map_keys(io, poll, &[0x4302, 0x4300]);
        for (now, bits) in [1, 0, 2, 0].into_iter().enumerate() {
            scan(events, now as u32, bits);
        }
        assert_eq!(request(io, poll, "led.mode\n"), b"0 ");
        io.event(crate::Event::Suspend);
        poll();
        io.event(crate::Event::Resume);
        poll();
        scan(events, 4, 0);
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        scan(events, 5, 0);
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
    });
}

pub(super) fn keyboard_reports(io: &Io, poll: &mut dyn FnMut(), reports: &[(u8, u8)]) {
    poll();
    for &(modifiers, usages) in reports {
        let mut expected = [0; 30];
        expected[..3].copy_from_slice(&[1, modifiers, usages]);
        assert_eq!(io.recv(0x81).unwrap(), expected);
        poll();
    }
    assert_eq!(io.recv(0x81), None);
}

#[test]
fn overflow_releases_keys_and_preserves_subsequent_input() {
    for count in [4, 8] {
        session(|io, events, poll| {
            map_keys(io, poll, &[0, 4]);
            io.limit_in(0x81, 0);
            for i in 0..12 {
                scan(events, i, u8::from(i == 0) | if i % 2 == 0 { 2 } else { 0 });
            }
            poll();
            io.limit_in(0x81, 1);
            for n in 0..count {
                poll();
                let packet = io.recv(0x81).unwrap();
                assert_eq!((packet[0], packet[2]), (1, if n % 2 == 0 { 16 } else { 0 }));
            }
            io.limit_in(0x81, 0);
            poll();
            while events.mouse(0, 1, 0, 0, 0) {}
            scan(events, 13, 2);
            scan(events, 14, 0);
            io.limit_in(0x81, 16);
            poll();
            super::release_reports(io);
            let mut key = [0; 30];
            key[0] = 1;
            key[2] = 16;
            assert_eq!(io.recv(0x81).unwrap(), key);
            key[2] = 0;
            assert_eq!(io.recv(0x81).unwrap(), key);
            assert_eq!(io.recv(0x81), None);
        });
    }
}

#[test]
fn auto_shift_setting_applies_to_an_ordinary_letter_without_remapping() {
    session(|io, events, poll| {
        let a = 1 << Key::A as u8;
        map_keys(io, poll, &[Key::A as u16]);
        scan(events, 10, 1);
        keyboard_reports(io, poll, &[(0, a)]);
        scan(events, 20, 0);
        keyboard_reports(io, poll, &[(0, 0)]);

        request(io, poll, "auto_shift.hold_ms 100\n");
        request(io, poll, "auto_shift.enabled 1\n");
        scan(events, 100, 1);
        scan(events, 180, 1);
        keyboard_reports(io, poll, &[]);
        scan(events, 190, 0);
        keyboard_reports(io, poll, &[(0, a), (0, 0)]);
        scan(events, 300, 1);
        scan(events, 401, 1);
        keyboard_reports(io, poll, &[(2, 0), (2, a)]);
        scan(events, 410, 0);
        keyboard_reports(io, poll, &[(2, 0), (0, 0)]);
        request(io, poll, "auto_shift.enabled 0\n");
        scan(events, 500, 1);
        keyboard_reports(io, poll, &[(0, a)]);
    });
}
