use super::{request, session};
use defy_protocol::{Packet, SLOT_SIZE};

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

        // Project the stock sender offline. No SPI lighting queue exists yet.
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

#[test]
fn synthetic_lens_notifications_share_usb_with_lighting_updates() {
    session(|io, events, poll| {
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
        let notifications = [
            (2, 0),
            (1, 1),
            (1, 2),
            (1, 0),
            (1, 3),
            (1, 0),
            (3, 1),
            (3, 0),
            (4, 2),
            (4, 0),
        ];
        for ((name, value), (kind, event)) in settings.into_iter().zip(notifications) {
            assert!(events.raw(&[0xaa, kind, event]));
            assert!(request(io, poll, &format!("{name} {value}\n")).is_empty());
            let mut expected = [0; 64];
            expected[..4].copy_from_slice(&[5, 0xaa, kind, event]);
            assert_eq!(io.recv(0x83).unwrap(), expected);
            assert_eq!(
                request(io, poll, &format!("{name}\n")),
                format!("{value} ").as_bytes()
            );
            assert_eq!(io.recv(0x83), None);
        }
        assert_eq!(events.leds(), 0);
        assert_eq!(events.take_raw(), None);
    });
}

#[test]
fn momentary_layer_changes_and_projected_lighting_and_lens_reports() {
    session(|io, events, poll| {
        let keys = format!("17451 {}", "0 ".repeat(799));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "keymap.onlyCustom 1\n");
        let mut matrix = defy_core::Matrix::default();
        for layer in [1, 0] {
            matrix.update(defy_protocol::Side::Left, [layer, 0, 0, 0, 0]);
            events.scan(&matrix);
            let active = request(io, poll, "layer.isActive 1\n");
            assert_eq!(
                active,
                if layer == 1 { "true " } else { "false " }.as_bytes()
            );
            assert_eq!(request(io, poll, "layer.isActive 0\n"), b"true ");

            // Inject the expected notifications until the port generates them.
            let mut mode = [0u8; 10];
            mode[..4].copy_from_slice(&0x244792f5u32.to_le_bytes());
            mode[8] = layer;
            let slot = stock_slot(21, &mode);
            assert_eq!(
                &slot[4..14],
                &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, layer, 0]
            );
            assert!(events.raw(&[0xaa, 2, layer]));
            poll();
            let mut report = [0; 64];
            report[..4].copy_from_slice(&[5, 0xaa, 2, layer]);
            assert_eq!(io.recv(0x83).unwrap(), report);
            assert_eq!(io.recv(0x83), None);
        }
    });
}
