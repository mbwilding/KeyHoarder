mod explicit;
mod injected;
mod macro_keys;
mod macro_layers;
mod macro_mouse;
mod macro_overlay;
mod nested;
mod oneshot;
mod overlap;
mod qukeys;
mod remap;
mod super_overlay;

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
fn focus_colour_indices_project_to_two_stock_half_layouts() {
    session(|io, _, poll| {
        let keys = "4 ".repeat(800);
        let colours: Vec<u8> = (0..1780).map(|i| (i % 16) as u8).collect();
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
            "keymap.onlyCustom 1\n".into(),
            format!("colormap.map {}\n", fields(&colours)),
            format!("palette {}\n", fields(&palette)),
        ] {
            assert!(request(io, poll, &line).is_empty());
        }
        for (name, expected) in [("palette", &palette), ("colormap.map", &colours)] {
            assert_eq!(
                request(io, poll, &format!("{name}\n")),
                format!("{} ", fields(expected)).as_bytes()
            );
        }

        // Project the stock sender independently of the runtime codec.
        for (command, start, len) in [(24, 0, 35), (25, 70, 53), (24, 35, 35), (25, 123, 53)] {
            for (layer, row) in colours.as_chunks::<178>().0.iter().enumerate() {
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
    request(io, poll, "keymap.onlyCustom 1\n");
}

fn scan(events: &Events, now: u32, bits: u8) {
    let mut matrix = Matrix::default();
    matrix.update(dygma_protocol::Side::Left, [bits, 0, 0, 0, 0]);
    events.tick(now);
    events.scan(&matrix);
}

pub(super) fn lens(io: &Io, kind: u8, event: u8) {
    let mut expected = [0; 64];
    expected[..4].copy_from_slice(&[5, 0xaa, kind, event]);
    assert_eq!(io.recv(0x83).unwrap(), expected);
}

#[test]
fn mapped_lens_gestures_share_usb_with_lighting_updates() {
    session(|io, events, poll| {
        map_keys(io, poll, &[54112, 54113, 54114, 54112, 17409]);
        let settings = [
            ("led.brightness", 187),
            ("led.brightnessUG", 48),
            ("led.brightness.wireless", 82),
            ("led.brightnessUG.wireless", 29),
            ("led.fade", 1),
            ("idleleds.time_limit", 600),
            ("idleleds.wireless", 180),
            ("idleleds.true_sleep", 1),
            ("idleleds.true_sleep_time", 900),
            ("led.mode", 0),
        ];
        let mut settings = settings.into_iter();
        for (now, bits, notification) in [
            (0, 1, None),
            (15, 0, None),
            (115, 0, None),
            (116, 0, Some((1, 1))),
            (120, 1, None),
            (320, 1, None),
            (321, 1, Some((1, 2))),
            (330, 1, None),
            (340, 0, Some((1, 0))),
            (350, 1, None),
            (351, 0, None),
            (360, 8, Some((1, 3))),
            (361, 0, Some((1, 0))),
            (370, 2, Some((3, 1))),
            (371, 0, Some((3, 0))),
            (380, 4, Some((4, 2))),
            (381, 0, Some((4, 0))),
            (390, 16, Some((2, 1))),
        ] {
            scan(events, now, bits);
            if let Some((kind, event)) = notification {
                let (name, value) = settings.next().unwrap();
                assert!(request(io, poll, &format!("{name} {value}\n")).is_empty());
                lens(io, kind, event);
                assert_eq!(
                    request(io, poll, &format!("{name}\n")),
                    format!("{value} ").as_bytes()
                );
            } else {
                poll();
            }
            assert_eq!(io.recv(0x83), None, "time {now}");
        }
        assert_eq!(settings.next(), None);
        assert_eq!(io.recv(0x83), None);
        assert_eq!(events.leds(), 0);
        assert_eq!(events.take_raw(), None);
    });
}

#[test]
fn lens_key_edges_win_over_first_overdue_timer_scan() {
    session(|io, events, poll| {
        map_keys(io, poll, &[54112]);
        scan(events, 0, 1);
        scan(events, 201, 0);
        scan(events, 302, 1);
        scan(events, 303, 0);
        poll();
        lens(io, 1, 3);
        lens(io, 1, 0);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn momentary_layer_changes_notify_lens_on_press_and_release() {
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
            lens(io, 2, layer);
            assert_eq!(io.recv(0x83), None);
        }
    });
}

#[test]
fn focus_layer_edits_notify_lens_in_activation_order() {
    session(|io, _, poll| {
        for (command, layers) in [
            ("layer.activate 5", &[5][..]),
            ("layer.activate 2", &[2]),
            ("layer.activate 5", &[]),
            ("layer.deactivate 5", &[2]),
            ("layer.deactivate 5", &[]),
            ("layer.moveTo 2", &[2]),
            ("layer.moveTo 2", &[2]),
            ("layer.activate 12", &[]),
            ("layer.state 1 0 2", &[]),
            ("layer.state 0 1 0 1", &[0, 0, 1, 3]),
            ("layer.state 0", &[0, 0]),
            ("settings.defaultLayer 4", &[4]),
        ] {
            assert!(request(io, poll, &format!("{command}\n")).is_empty());
            for &layer in layers {
                lens(io, 2, layer);
            }
            assert_eq!(io.recv(0x83), None, "{command}");
        }
    });
}

#[test]
fn combo_and_macro_actions_produce_lens_edges_without_keyboard_reports() {
    session(|io, events, poll| {
        map_keys(io, poll, &[4, 5]);
        let combo = format!("1 0 1 255 255 255 255 0 1 54113 {}", "0 ".repeat(279));
        request(io, poll, &format!("combos.map {combo}\n"));
        scan(events, 1, 3);
        scan(events, 2, 0);
        poll();
        lens(io, 3, 1);
        lens(io, 3, 0);
        assert_eq!(io.recv(0x83), None);
        request(io, poll, "macros.map 5 211 98 0 0\n");
        request(io, poll, "macros.trigger 0\n");
        scan(events, 3, 0);
        scan(events, 4, 0);
        scan(events, 5, 0);
        poll();
        lens(io, 4, 2);
        lens(io, 4, 0);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn pending_lens_taps_and_blocked_writes_do_not_cross_usb_sessions() {
    for suspend in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[54112, 54113]);
            io.limit_in(0x83, 0);
            scan(events, 1, 2);
            poll();
            scan(events, 2, 0);
            scan(events, 3, 1);
            scan(events, 4, 0);
            poll();
            assert_eq!(io.recv(0x83), None);
            io.event(if suspend {
                Event::Suspend
            } else {
                Event::Reset
            });
            poll();
            assert!(!events.online());
            io.limit_in(0x83, 16);
            if suspend {
                io.event(Event::Resume);
                poll();
                super::released(io);
            } else {
                address_and_configure(io, poll);
            }
            scan(events, 200, 0);
            poll();
            assert_eq!(io.recv(0x83), None);
            scan(events, 201, 2);
            scan(events, 202, 0);
            poll();
            lens(io, 3, 1);
            lens(io, 3, 0);
            assert_eq!(io.recv(0x83), None);
        });
    }
}

#[test]
fn resume_closes_only_delivered_lens_holds() {
    session(|io, events, poll| {
        map_keys(io, poll, &[54112, 54114]);
        scan(events, 1, 1);
        scan(events, 202, 1);
        poll();
        lens(io, 1, 2);
        io.limit_in(0x83, 0);
        scan(events, 203, 3);
        poll();
        io.event(Event::Suspend);
        poll();
        scan(events, 210, 0);
        io.limit_in(0x83, 16);
        io.event(Event::Resume);
        poll();
        super::release_reports(io);
        lens(io, 1, 0);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn lens_backpressure_preserves_typing_and_converges_on_final_state() {
    session(|io, events, poll| {
        map_keys(io, poll, &[54114, 4]);
        io.limit_in(0x83, 0);
        for now in 0..48 {
            scan(events, now, 1 - (now % 2) as u8);
            poll();
        }
        scan(events, 48, 2);
        scan(events, 49, 0);
        request(io, poll, "layer.moveTo 3\n");
        request(io, poll, "layer.moveTo 1\n");
        assert_eq!(io.recv(0x83), None);
        io.limit_in(0x83, 64);
        poll();
        let mut keys = Vec::new();
        let mut layer = None;
        let mut hold = None;
        while let Some(packet) = io.recv(0x83) {
            match packet[..] {
                [1, ..] => keys.push(packet[2]),
                [5, 0xaa, 2, value, ..] => layer = Some(value),
                [5, 0xaa, 4, value, ..] => hold = Some(value),
                _ => panic!("unexpected HID packet {packet:?}"),
            }
        }
        assert_eq!(keys, [16, 0]);
        assert_eq!(layer, Some(1));
        assert_eq!(hold, Some(0));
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
        io.limit_in(0x83, 0);
        bridge.transfer(left, 1, &[2, 1]).unwrap();
        let keys = frame(left, dygma_protocol::HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
        bridge.transfer(left, 1, &keys).unwrap();
        poll();
        assert_eq!(io.recv(0x83), None);

        io.event(Event::Reset);
        poll();
        io.limit_in(0x83, 16);
        super::mount(io, poll);
        super::release_reports(io);
        lens(io, 2, 1);
        assert_eq!(io.recv(0x83), None);

        bridge.tick(1001, [false; 2]);
        poll();
        lens(io, 2, 0);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn a_later_tap_cannot_displace_the_release_of_an_outstanding_hold() {
    for delivered in [true, false] {
        session(|io, events, poll| {
            map_keys(io, poll, &[54112]);
            if !delivered {
                io.limit_in(0x83, 0);
            }
            scan(events, 1, 1);
            scan(events, 202, 1);
            poll();
            if delivered {
                lens(io, 1, 2);
                io.limit_in(0x83, 0);
                request(io, poll, "layer.moveTo 0\n");
            }
            scan(events, 203, 0);
            for _ in 0..15 {
                request(io, poll, "layer.moveTo 0\n");
            }
            scan(events, 204, 1);
            scan(events, 205, 0);
            scan(events, 306, 0);
            poll();
            assert_eq!(io.recv(0x83), None);
            io.limit_in(0x83, 64);
            poll();
            if delivered {
                lens(io, 2, 0);
            } else {
                lens(io, 1, 2);
            }
            lens(io, 1, 0);
            lens(io, 2, 0);
            lens(io, 1, 1);
            assert_eq!(io.recv(0x83), None);
        });
    }
}

#[test]
fn legacy_edits_share_pixels_and_ignore_unmapped_indices() {
    session(|io, _, poll| {
        request(io, poll, "led.setAll 11 22 33\n");
        for (a, b) in [(35, 69), (68, 102), (177, 0)] {
            request(io, poll, &format!("led.at {a} 4 5 6\n"));
            assert_eq!(request(io, poll, &format!("led.at {b}\n")), b"4 5 6 ");
            request(io, poll, &format!("led.at {b} 7 8 9\n"));
            assert_eq!(request(io, poll, &format!("led.at {a}\n")), b"7 8 9 ");
        }
        request(io, poll, "led.at 176 255 0 0\n");
        assert_eq!(request(io, poll, "led.at 176\n"), b"7 8 9 ");
        for i in [175, 178, 255] {
            request(io, poll, &format!("led.at {i} 1 2 3\n"));
            assert_eq!(request(io, poll, &format!("led.at {i}\n")), b"0 0 0 ");
        }
        for i in [34, 103, 121, 122, 174] {
            assert_eq!(request(io, poll, &format!("led.at {i}\n")), b"11 22 33 ");
        }
        assert_eq!(request(io, poll, "led.at 256\n"), b"");
        assert_eq!(request(io, poll, "led.at 0\n"), b"7 8 9 ");
    });
}

#[test]
fn legacy_layer_refresh_tracks_focus_and_physical_changes() {
    session(|io, events, poll| {
        map_keys(io, poll, &[17451, 17152]);
        let indices = format!("colormap.map {}1 1\n", "0 ".repeat(354));
        request(io, poll, &indices);
        request(io, poll, "palette 11 12 13 14 21 22 23 24\n");
        assert_eq!(request(io, poll, "led.at 0\n"), b"11 12 13 ");
        request(io, poll, "led.theme 9 9 9 6 5 4\n");
        for (now, down, expected) in [(1, 1, b"21 22 23 "), (2, 0, b"11 12 13 ")] {
            scan(events, now, down);
            assert_eq!(request(io, poll, "led.at 177\n"), expected);
            assert_eq!(request(io, poll, "led.at 1\n"), b"6 5 4 ");
            lens(io, 2, down);
        }
        request(io, poll, "led.at 0 9 8 7\n");
        request(io, poll, "layer.moveTo 0\n");
        assert_eq!(request(io, poll, "led.at 0\n"), b"11 12 13 ");
        lens(io, 2, 0);
        scan(events, 3, 2);
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        assert_eq!(request(io, poll, "led.at 1\n"), b"0 0 0 ");
        request(io, poll, "led.setAll 1 2 3\n");
        request(io, poll, "layer.activate 1\n");
        assert_eq!(request(io, poll, "led.at 0\n"), b"1 2 3 ");
        request(io, poll, "led.mode 0\n");
        assert_eq!(request(io, poll, "led.at 0\n"), b"21 22 23 ");
        request(io, poll, "led.setAll 1 2 3\n");
        request(io, poll, "colormap.map 7 8\n");
        assert_eq!(request(io, poll, "led.at 1\n"), b"0 0 0 ");
        assert_eq!(request(io, poll, "led.at 0\n"), b"21 22 23 ");
    });
}

#[test]
fn focus_effect_steps_share_the_physical_key_state_and_refresh_legacy_colours() {
    session(|io, events, poll| {
        map_keys(io, poll, &[17152]);
        request(io, poll, "palette 12 34 56 78\n");
        request(io, poll, "led.setAll 1 2 3\n");
        io.send(1, b"led.mode ne");
        poll();
        assert_eq!(io.recv(0x82), None);
        assert!(request(io, poll, "xt\n").is_empty());
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        assert_eq!(request(io, poll, "led.at 0\n"), b"0 0 0 ");
        scan(events, 1, 1);
        scan(events, 2, 0);
        request(io, poll, "led.mode previous\n");
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        request(io, poll, "led.setAll 4 5 6\n");
        request(io, poll, "led.mode p\n");
        assert_eq!(request(io, poll, "led.mode\n"), b"0 ");
        assert_eq!(request(io, poll, "led.at 0\n"), b"12 34 56 ");
        assert_eq!(request(io, poll, "led.at 1\n"), b"0 0 0 ");
        assert_eq!(io.recv(0x83), None);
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
                    assert_eq!(io.recv(0x83).unwrap(), report);
                }
            }
            assert_eq!(io.recv(0x83), None);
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
fn malformed_or_interrupted_edits_preserve_all_three_tables() {
    session(|io, _, poll| {
        request(io, poll, "palette 10 20 30 40\n");
        request(io, poll, "colormap.map 5 6\n");
        request(io, poll, "led.theme 7 8 9\n");
        let queries = ["palette\n", "colormap.map\n", "led.theme\n"];
        let expected = queries.map(|query| request(io, poll, query));
        for (name, count, group) in [
            ("palette", 64, 4),
            ("colormap.map", 1780, 2),
            ("led.theme", 534, 3),
        ] {
            for n in [count + group, count - 1, group + 1] {
                request(io, poll, &format!("{name} {}\n", "1 ".repeat(n)));
            }
            io.send(1, format!("{name} {}", "2 ".repeat(group)).as_bytes());
            poll();
            io.event(Event::Reset);
            poll();
            address_and_configure(io, poll);
            assert_eq!(queries.map(|query| request(io, poll, query)), expected);
        }
    });
}

#[test]
fn toggle_keeps_last_disabled_effect_until_shift_is_known() {
    session(|io, events, poll| {
        map_keys(io, poll, &[0x4302, 0x4300, 0x4301, 0xe1]);
        request(io, poll, "led.setAll 11 22 33\n");
        for (now, bits) in [1, 1, 0, 2, 0, 4, 0].into_iter().enumerate() {
            scan(events, now as u32, bits);
        }
        assert_eq!(request(io, poll, "led.mode\n"), b"0 ");
        assert_eq!(request(io, poll, "led.at 1\n"), b"0 0 0 ");
        assert_eq!(io.recv(0x83), None);
        request(io, poll, "led.at 1 12 13 14\n");
        request(io, poll, "led.mode n\n");
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        assert_eq!(request(io, poll, "led.at 1\n"), b"12 13 14 ");
        scan(events, 7, 1 | 8);
        scan(events, 8, 8);
        assert_eq!(request(io, poll, "led.mode\n"), b"2 ");
        assert_eq!(request(io, poll, "led.at 1\n"), b"0 0 0 ");
        assert_eq!(io.recv(0x83).unwrap()[..2], [1, 2]);
        scan(events, 9, 0);
        assert_eq!(request(io, poll, "led.mode\n"), b"2 ");
    });
}

#[test]
fn disabled_refresh_guard_stops_at_stock_mode_eight() {
    session(|io, events, poll| {
        map_keys(io, poll, &[0x4302]);
        scan(events, 0, 1);
        scan(events, 1, 0);
        request(io, poll, "led.setAll 11 22 33\n");
        request(io, poll, "palette 1 2 3 4\n");
        request(io, poll, "led.mode 7\n");
        assert_eq!(request(io, poll, "led.at 0\n"), b"11 22 33 ");
        request(io, poll, "led.mode 8\n");
        assert_eq!(request(io, poll, "led.at 0\n"), b"0 0 0 ");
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
        assert_eq!(io.recv(0x83).unwrap(), expected);
        poll();
    }
    assert_eq!(io.recv(0x83), None);
}

#[test]
fn queued_release_refreshes_the_tap_clock_and_can_cross_holdstart() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
        request(io, poll, "superkeys.holdstart 10\n");
        request(io, poll, "superkeys.timeout 20\n");
        map_keys(io, poll, &[53980]);
        for (now, bits) in [(100, 1), (106, 1), (110, 0), (130, 0)] {
            scan(events, now, bits);
            poll();
            assert_eq!(io.recv(0x83), None, "unexpected report at {now}");
        }
        scan(events, 131, 0);
        keyboard_reports(io, poll, &[(0, 1 << 4), (0, 0)]);
        scan(events, 200, 1);
        scan(events, 206, 1);
        scan(events, 211, 0);
        keyboard_reports(io, poll, &[(0, 1 << 5), (0, 0)]);
        scan(events, 240, 0);
        keyboard_reports(io, poll, &[]);
    });
}

#[test]
fn delayed_superkey_tap_replays_only_modifiers_down_at_first_press() {
    for (modifier, live, cached) in [
        (Key::LCtrl, 0x01, 0x01),
        (Key::LShift, 0x02, 0x02),
        (Key::LAlt, 0x04, 0x04),
        (Key::LGui, 0x08, 0x08),
        (Key::RCtrl, 0x10, 0x01),
        (Key::RShift, 0x20, 0x02),
        (Key::RAlt, 0x40, 0x40),
        (Key::RGui, 0x80, 0x08),
    ] {
        for modifier_first in [true, false] {
            session(|io, events, poll| {
                request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
                request(io, poll, "superkeys.timeout 20\n");
                map_keys(io, poll, &[53980, modifier as u16]);
                scan(events, 1, if modifier_first { 2 } else { 1 });
                scan(events, 2, 3);
                keyboard_reports(io, poll, &[(live, 0)]);
                scan(events, 3, 1);
                scan(events, 4, 0);
                scan(events, 24, 0);
                keyboard_reports(io, poll, &[(0, 0)]);
                scan(events, 25, 0);
                if modifier_first {
                    keyboard_reports(
                        io,
                        poll,
                        &[(cached, 0), (cached, 1 << 4), (cached, 0), (0, 0)],
                    );
                } else {
                    keyboard_reports(io, poll, &[(0, 1 << 4), (0, 0)]);
                }
            });
        }
    }
}

#[test]
fn cached_superkey_modifier_combines_with_live_modifier_then_releases() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
        request(io, poll, "superkeys.timeout 20\n");
        map_keys(io, poll, &[53980, Key::LShift as u16, Key::RAlt as u16]);
        for (now, bits) in [(1, 2), (2, 3), (3, 7), (4, 5), (5, 4), (25, 4)] {
            scan(events, now, bits);
        }
        keyboard_reports(io, poll, &[(2, 0), (0x42, 0), (0x40, 0)]);
        scan(events, 26, 4);
        keyboard_reports(io, poll, &[(0x42, 0), (0x42, 1 << 4), (0x42, 0), (0x40, 0)]);
        scan(events, 27, 0);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn intervening_held_shift_keeps_b_from_interrupting_a_superkey() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
        request(io, poll, "superkeys.timeout 20\n");
        map_keys(io, poll, &[53980, Key::LShift as u16, Key::B as u16]);
        scan(events, 1, 1);
        scan(events, 2, 3);
        scan(events, 3, 7);
        keyboard_reports(io, poll, &[(2, 0), (2, 1 << 5)]);
        for (now, bits) in [(4, 3), (5, 1), (6, 0), (26, 0)] {
            scan(events, now, bits);
        }
        keyboard_reports(io, poll, &[(2, 0), (0, 0)]);
        scan(events, 27, 0);
        keyboard_reports(io, poll, &[(0, 1 << 4), (0, 0)]);
    });
}

#[test]
fn interrupting_letter_follows_the_superkey_and_uses_its_own_release() {
    for still_down in [true, false] {
        session(|io, events, poll| {
            request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
            map_keys(io, poll, &[53980, Key::B as u16]);
            scan(events, 1, 1);
            if !still_down {
                scan(events, 2, 0);
            }
            let bits = u8::from(still_down) | 2;
            scan(events, 3, bits);
            if still_down {
                keyboard_reports(io, poll, &[(0, 1 << 4)]);
            } else {
                keyboard_reports(io, poll, &[(0, 1 << 4), (0, 0)]);
            }
            scan(events, 4, bits);
            let held = if still_down { 1 << 4 } else { 0 };
            keyboard_reports(io, poll, &[(0, held | (1 << 5))]);
            scan(events, 5, 2);
            if still_down {
                keyboard_reports(io, poll, &[(0, 1 << 5)]);
            }
            scan(events, 6, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn superkey_hold_injects_the_initial_modifier_for_one_scan_only() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
        request(io, poll, "superkeys.holdstart 10\n");
        map_keys(io, poll, &[53980, Key::LShift as u16]);
        for (now, bits) in [(1, 2), (2, 3), (3, 1)] {
            scan(events, now, bits);
        }
        keyboard_reports(io, poll, &[(2, 0), (0, 0)]);
        scan(events, 13, 1);
        keyboard_reports(io, poll, &[(2, 0), (2, 1 << 5)]);
        scan(events, 14, 1);
        keyboard_reports(io, poll, &[(0, 1 << 5)]);
        scan(events, 15, 0);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn duplicate_binding_refreshes_before_expiry_on_the_same_scan() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 4 5 6 7 8 1\n");
        request(io, poll, "superkeys.timeout 20\n");
        map_keys(io, poll, &[53980, 53980]);
        scan(events, 1, 1);
        scan(events, 2, 0);
        scan(events, 23, 2);
        keyboard_reports(io, poll, &[]);
        scan(events, 24, 0);
        scan(events, 44, 0);
        keyboard_reports(io, poll, &[]);
        scan(events, 45, 0);
        keyboard_reports(io, poll, &[(0, 1 << 7), (0, 0)]);
    });
}

#[test]
fn overflow_cancels_a_pending_lens_write_and_releases_only_a_delivered_hold() {
    for delivered in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[54114, 4]);
            io.limit_in(0x83, 0);
            for i in 0..12 {
                scan(events, i, u8::from(i == 0) | if i % 2 == 0 { 2 } else { 0 });
            }
            poll();
            io.limit_in(0x83, 1);
            for n in 0..if delivered { 8 } else { 4 } {
                if n == 4 {
                    poll();
                    lens(io, 4, 2);
                }
                poll();
                let packet = io.recv(0x83).unwrap();
                assert_eq!((packet[0], packet[2]), (1, if n % 2 == 0 { 16 } else { 0 }));
            }
            io.limit_in(0x83, 0);
            poll();
            while events.mouse(0, 1, 0, 0, 0) {}
            scan(events, 13, 2);
            scan(events, 14, 0);
            io.limit_in(0x83, 16);
            poll();
            super::release_reports(io);
            if delivered {
                lens(io, 4, 0);
            }
            let mut key = [0; 30];
            key[0] = 1;
            key[2] = 16;
            assert_eq!(io.recv(0x83).unwrap(), key);
            key[2] = 0;
            assert_eq!(io.recv(0x83).unwrap(), key);
            assert_eq!(io.recv(0x83), None);
        });
    }
}

fn gestures(io: &Io, poll: &mut dyn FnMut(), expected: &[(u8, u8)]) {
    poll();
    for &(kind, value) in expected {
        lens(io, kind, value);
        poll();
    }
    assert_eq!(io.recv(0x83), None);
}
