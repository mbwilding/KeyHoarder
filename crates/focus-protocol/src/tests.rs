use super::*;

fn send<'a>(focus: &'a mut Focus, command: &[u8]) -> &'a [u8] {
    for &byte in command {
        assert!(focus.push(byte).is_none());
    }
    focus.push(b'\n').unwrap()
}

#[test]
fn every_decimal_reply_matches_the_focus_wire_format() {
    extern crate std;
    let mut reply = Focus::default().reply;
    for value in 0..=u16::MAX {
        let expected = std::format!("{value} ");
        let start = reply.bytes.len() - expected.len();
        reply.len = start;
        reply.bytes[start - 1] = b'!';
        reply.number(value);
        assert_eq!(reply.bytes[start - 1], b'!');
        assert_eq!(&reply.bytes[start..reply.len], expected.as_bytes());
    }
}

#[test]
fn reset_during_alias_rebuild_finishes_before_readback_or_another_remap() {
    for cut in 0..=9 {
        let mut focus = Focus::default();
        send(&mut focus, b"keymap.custom 53980 53981");
        for row in focus
            .model
            .settings
            .superkeys
            .as_chunks_mut::<6>()
            .0
            .iter_mut()
        {
            *row = [8, 224, 1, 1, 1, 1];
        }
        send(&mut focus, b"superkeys.map 4 224 1 1 1 1 5 225 1 1 1 1");
        for batch in 0..cut {
            assert_eq!(focus.remap_step(), batch < 8);
        }
        focus.reset_line();
        assert!(send(&mut focus, b"keymap.custom").starts_with(b"53980 53981 "));
        send(&mut focus, b"superkeys.map 6 226 1 1 1 1 7 227 1 1 1 1");
        while focus.remap_step() {}
        assert_eq!(&focus.model.custom[..2], &[0xc217, 0xc318]);
        assert!(send(&mut focus, b"keymap.custom").starts_with(b"53980 53981 "));
    }
}

#[test]
fn reboot_requires_exact_confirmation_and_a_verified_backend() {
    let mut f = Focus::default();
    let confirm = b"bootloader.reboot confirm";
    send(&mut f, confirm);
    assert!(!f.take_bootloader_request());
    f.set_bootloader_available(true);
    for line in [
        b"upgrade.neuron".as_slice(),
        b"bootloader.reboot",
        b"bootloader.reboot confirm ",
        b"bootloader.reboot confirm\0",
        b"bootloader.reboot CONFIRM",
        b"bootloader.reboot confirm\rx",
        b"bootloader.reboot  confirm",
    ] {
        send(&mut f, line);
        assert!(!f.take_bootloader_request());
    }
    assert_eq!(send(&mut f, confirm), END);
    assert!(f.take_bootloader_request());
    assert!(!f.take_bootloader_request());
    send(&mut f, confirm);
    f.reset_line();
    assert!(!f.take_bootloader_request());
    for &b in b"bootloader.reboot " {
        f.push(b);
    }
    f.reset_line();
    send(&mut f, b"confirm");
    assert!(!f.take_bootloader_request());
}

#[test]
fn malformed_lines_and_overflow_cannot_change_settings() {
    let mut f = Focus::default();
    send(&mut f, b"mouse.speedDelay 34 1\r");
    for line in [
        b"mouse.speedDelay 9 1 2".as_slice(),
        b"mouse.speedDelay 65536",
        b"mouse.speedDelay 1\r2",
        b"mouse.speedDelay -1",
        b"mouse.speedDelay 12\0",
    ] {
        send(&mut f, line);
        assert_eq!(send(&mut f, b"mouse.speedDelay"), b"290 \r\n.\r\n");
    }
    for b in b"macros.map "
        .iter()
        .copied()
        .chain(b"1 ".iter().copied().cycle().take(2049 * 2))
    {
        f.push(b);
    }
    assert_eq!(f.push(b'\n'), Some(END));
    assert!(send(&mut f, b"macros.map").starts_with(b"0 0 "));
    send(&mut f, b"macros.map 3 4 256");
    assert!(send(&mut f, b"macros.map").starts_with(b"0 0 "));
    for _ in 0..256 {
        f.push(b'x');
    }
    assert_eq!(send(&mut f, b"version"), END);
    assert!(send(&mut f, b"version").starts_with(b"v"));
}

#[test]
fn a_session_reset_preserves_completed_edits_only() {
    let mut f = Focus::default();
    send(&mut f, b"led.setAll 1 2 3");
    for &b in b"led.at 0 4 5 6" {
        f.push(b);
    }
    f.reset_line();
    assert_eq!(send(&mut f, b"led.at 0"), b"1 2 3 \r\n.\r\n");
    send(&mut f, b"led.at 0 6 5 4");
    assert_eq!(send(&mut f, b"led.at 0"), b"6 5 4 \r\n.\r\n");
    assert_eq!(send(&mut f, b"led.at 177"), b"6 5 4 \r\n.\r\n");
    assert_eq!(send(&mut f, b"led.at 178"), b"0 0 0 \r\n.\r\n");
}

#[test]
fn legacy_queries_use_current_wired_peers_and_real_chip_fields() {
    let mut f = Focus::default();
    assert_eq!(send(&mut f, b"upgrade.isReady"), b"false \r\n.\r\n");
    assert_eq!(send(&mut f, b"wireless.battery.forceRead"), END);
    assert_eq!(send(&mut f, b"hardware.sideLeft"), b"0 \r\n.\r\n");
    f.telemetry.left.connected = true;
    f.telemetry.right.connected = true;
    assert_eq!(send(&mut f, b"hardware.sideLeft"), b"1 \r\n.\r\n");
    assert_eq!(send(&mut f, b"hardware.sideRight"), b"2 \r\n.\r\n");
    f.telemetry.left.version = Some(0x01020304);
    f.telemetry.right.version = Some(7);
    assert_eq!(send(&mut f, b"hardware.side_ver"), b"0 0 \r\n.\r\n");
    assert_eq!(send(&mut f, b"hardware.chip_info"), END);
    f.set_device_id([0xabc, 0x01234567]);
    f.chip_info = Some([0x52833, 0x1234, 0xa, 128, 512]);
    assert_eq!(send(&mut f,b"hardware.chip_info"),b"DEVICEID= 1234567     abc\nPART=52833\nVARIANT=1234\nPACKAGE=a\nRAM=128\nFLASH=512 \r\n.\r\n");
}

#[test]
fn help_tracks_stock_commands_and_excludes_unimplemented_operations() {
    let mut f = Focus::default();
    f.set_device_id([0, 1]);
    f.chip_info = Some([0; 5]);
    let help = core::str::from_utf8(send(&mut f, b"help")).unwrap();
    let mut count = 0;
    for name in STOCK_HELP.split_whitespace() {
        let omitted = (name.starts_with("upgrade.") && name != "upgrade.keyscanner.isConnected")
            || name == "wireless.rf.syncPairing";
        assert_eq!(help.lines().any(|line| line == name), !omitted, "{name}");
        count += 1;
    }
    assert_eq!(count, 89);
    assert_eq!(
        help.lines()
            .filter(|line| STOCK_HELP.lines().any(|s| s == *line && !s.is_empty()))
            .count(),
        77
    );
    assert!(
        help.split_whitespace()
            .all(|name| name == "." || STOCK_HELP.lines().any(|s| s == name))
    );
}

#[test]
fn disabled_updater_cannot_select_a_half_or_request_a_reboot() {
    let mut f = Focus::default();
    f.set_bootloader_available(true);
    f.telemetry.left.connected = true;
    f.telemetry.right.connected = true;
    for line in [
        b"upgrade.start".as_slice(),
        b"upgrade.keyscanner.isBootloader 0",
        b"upgrade.keyscanner.isBootloader 1",
        b"upgrade.keyscanner.isConnected",
        b"upgrade.keyscanner.isConnected 2",
        b"upgrade.keyscanner.isConnected 0 1",
        b"upgrade.keyscanner.begin 1",
        b"upgrade.keyscanner.isReady",
        b"upgrade.keyscanner.getInfo",
        b"upgrade.keyscanner.getWriteSize",
        b"upgrade.neuron",
        b"upgrade.end",
    ] {
        assert_eq!(send(&mut f, line), END);
        assert!(!f.take_bootloader_request());
    }
    for line in [
        b"upgrade.keyscanner.isConnected 0".as_slice(),
        b"upgrade.keyscanner.isConnected 1",
        b"upgrade.isReady",
        b"upgrade.keyscanner.validate",
        b"upgrade.keyscanner.finish",
        b"upgrade.keyscanner.sendStart",
    ] {
        assert_eq!(send(&mut f, line), b"false \r\n.\r\n");
    }
}

#[test]
fn binary_half_data_is_never_a_focus_command() {
    let mut f = Focus::default();
    f.set_bootloader_available(true);
    for size in [1u32, 72, 256, 0, 257, u32::MAX] {
        let bytes = b"upgrade.keyscanner.sendWrite "
            .iter()
            .copied()
            .chain(0x0a00u32.to_le_bytes())
            .chain(size.to_le_bytes());
        let valid = size == 256;
        for (i, byte) in bytes.enumerate() {
            let reply = f.push(byte);
            if !valid && i == upgrade::WRITE.len() + 8 {
                assert_eq!(reply, Some(b"false \r\n.\r\n".as_slice()));
            } else {
                assert!(reply.is_none());
            }
        }
        let body = b"\nbootloader.reboot confirm\nmouse.speed 19\n";
        for byte in body
            .iter()
            .copied()
            .cycle()
            .take(if valid { size as usize } else { 100 })
            .chain([10, 0, 13])
        {
            assert!(f.push(byte).is_none());
            assert!(!f.take_bootloader_request());
        }
        if valid {
            assert_eq!(f.push(10), Some(b"false \r\n.\r\n".as_slice()));
        } else {
            f.reset_line();
        }
        assert_eq!(send(&mut f, b"mouse.speed"), b"1 \r\n.\r\n");
    }
}

#[test]
fn macro_readback_formats_only_the_requested_packet() {
    let mut f = Focus::default();
    for &byte in b"macros.map" {
        assert!(f.push_stream(byte).is_none());
    }
    {
        let mut response = f.push_stream(b'\n').unwrap();
        assert_eq!(response.out.len, 0);
        for index in 1..=64 {
            assert_eq!(response.next_packet(64), b"0 ".repeat(32));
            assert_eq!(response.out.len, index * 64);
        }
        assert_eq!(response.next_packet(64), END);
    }
    assert_eq!(send(&mut f, b"mouse.speed"), b"1 \r\n.\r\n");
}

fn layer_command(f: &mut Focus, k: &mut Keyboard, command: &[u8], expected: &[u8]) {
    f.update_keyboard(k);
    assert_eq!(send(f, command), END);
    let mut reports = expected.iter();
    f.apply_keyboard_with(k, |out| {
        assert_eq!(out, Output::Lens([0xaa, 2, *reports.next().unwrap()]));
    });
    assert_eq!(reports.next(), None);
    assert_eq!(k.active_layers(), f.active);
    f.apply_keyboard_with(k, |_| panic!("duplicate notification"));
}

#[test]
fn lens_reports_changed_layer_membership_and_every_move() {
    let mut f = Focus::default();
    let mut k = Keyboard::default();
    let mut command =
        |input: &[u8], expected: &[u8]| layer_command(&mut f, &mut k, input, expected);
    command(b"layer.activate 8", &[8]);
    command(b"layer.activate 2", &[2]);
    command(b"layer.activate 8", &[]);
    command(b"layer.deactivate 8", &[2]);
    command(b"layer.deactivate 8", &[]);
    command(b"layer.moveTo 2", &[2]);
    command(b"layer.moveTo 2", &[2]);
    command(b"settings.defaultLayer 2", &[2]);
    command(b"layer.deactivate 2", &[0]);
    assert_eq!(k.active_layers(), 0);
    assert_eq!(k.top_layer(), 0);
}

#[test]
fn lens_reports_state_rebuild_in_stock_order_and_rejects_invalid_edits() {
    let mut f = Focus::default();
    let mut k = Keyboard::default();
    let mut command =
        |input: &[u8], expected: &[u8]| layer_command(&mut f, &mut k, input, expected);
    command(b"layer.activate 3", &[3]);
    command(b"layer.activate 1", &[1]);
    command(b"layer.state 1 1 0 1", &[0, 0, 0, 1, 3]);
    command(b"layer.state 0 1 2", &[]);
    command(b"layer.activate 12", &[]);
    assert_eq!(k.top_layer(), 3);
    assert_eq!(k.active_layers(), 0b1011);
    layer_command(&mut f, &mut k, b"layer.state 0", &[0, 0]);
    assert_eq!(k.active_layers(), 0);
}

#[test]
fn lens_applies_focus_actions_to_the_latest_physical_layer_stack() {
    let mut f = Focus::default();
    let mut k = Keyboard::default();
    f.update_keyboard(&k);
    send(&mut f, b"layer.activate 1");
    k.set_active_layers(1 << 11);
    f.apply_keyboard_with(&mut k, |out| assert_eq!(out, Output::Lens([0xaa, 2, 1])));
    assert_eq!(k.active_layers(), (1 << 11) | 2);
    assert_eq!(k.top_layer(), 1);
    layer_command(&mut f, &mut k, b"keymap.onlyCustom 1", &[1]);
    assert_eq!(k.active_layers(), 2);
    layer_command(&mut f, &mut k, b"keymap.onlyCustom 1", &[]);
    layer_command(&mut f, &mut k, b"layer.activate 11", &[]);
}

#[test]
fn mode_steps_follow_stock_from_every_numeric_mode() {
    let mut f = Focus::default();
    for (step, expected) in [
        (
            b"led.mode next".as_slice(),
            [1, 2, 3, 4, 5, 6, 7, 0, 0, 0, 0],
        ),
        (b"led.mode previous", [8, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]),
    ] {
        for (start, end) in expected.into_iter().enumerate() {
            f.model.settings.mode = start as u8;
            assert_eq!(send(&mut f, step), END);
            assert_eq!(f.model.settings.mode, end);
        }
    }
}

#[test]
fn numeric_mode_checks_the_low_byte_before_scheduling_refresh() {
    extern crate std;
    let mut focus = Focus::default();
    for raw in 0..=u16::MAX {
        focus.model.settings.mode = 7;
        focus.model.lighting.mode = false;
        let id = raw as u8;
        let line = std::format!("led.mode {raw}");
        assert_eq!(send(&mut focus, line.as_bytes()), END);
        assert_eq!(focus.model.settings.mode, if id < 11 { id } else { 7 });
        assert_eq!(focus.model.lighting.mode, id < 11);
    }
}

#[test]
fn effect_peek_is_scoped_to_the_first_mode_argument_byte() {
    let mut f = Focus::default();
    for &byte in b"led.mode next" {
        assert!(f.push(byte).is_none());
    }
    f.reset_line();
    for input in [
        b"led.mode N".as_slice(),
        b"led.mode  p",
        b"led.mode 1p",
        b"led.mode 1 n",
        b"led.fade p",
        b"led.mode 11",
    ] {
        assert_eq!(send(&mut f, input), END);
        assert!(!f.model.lighting.mode);
    }
    assert_eq!(send(&mut f, b"led.mode nonsense 10\r"), END);
    assert_eq!(send(&mut f, b"led.mode"), b"1 \r\n.\r\n");
    assert_eq!(send(&mut f, b"led.mode p 3"), END);
    assert_eq!(send(&mut f, b"led.mode"), b"0 \r\n.\r\n");
}

#[test]
fn radio_power_checks_the_low_byte_and_channel_hop_retains_both_bytes() {
    let mut focus = Focus::default();
    for (command, expected) in [
        ("wireless.rf.power 2", b"2 \r\n.\r\n"),
        ("wireless.rf.power 3", b"2 \r\n.\r\n"),
        ("wireless.rf.power 255", b"2 \r\n.\r\n"),
        ("wireless.rf.power 256", b"0 \r\n.\r\n"),
        ("wireless.rf.power 513", b"1 \r\n.\r\n"),
        ("wireless.rf.power 65535", b"1 \r\n.\r\n"),
    ] {
        assert_eq!(send(&mut focus, command.as_bytes()), END);
        assert_eq!(send(&mut focus, b"wireless.rf.power"), expected);
    }
    assert_eq!(send(&mut focus, b"wireless.rf.channelHop 65535"), END);
    assert_eq!(
        send(&mut focus, b"wireless.rf.channelHop"),
        b"65535 \r\n.\r\n"
    );
}

#[test]
fn compact_packets_match_complete_responses_at_every_usb_packet_size() {
    let mut focus = Focus::default();
    focus.model.settings.macros.fill(255);
    focus.model.settings.superkeys.fill(65535);
    focus.model.settings.combos.fill(65535);
    focus.model.custom.fill(65535);
    focus.model.settings.colors.fill(255);
    focus.set_device_id([1, 2]);
    focus.chip_info = Some([3; 5]);
    for name in [
        "help",
        "macros.map",
        "superkeys.map",
        "keymap.custom",
        "keymap.default",
        "combos.map",
        "colormap.map",
        "led.theme",
        "palette",
        "hardware.chip_info",
    ] {
        let expected = send(&mut focus, name.as_bytes()).to_vec();
        for size in (1..=64).chain([WINDOW - OVERRUN]) {
            for byte in name.bytes() {
                assert!(focus.push_stream(byte).is_none());
            }
            let mut reply = focus.push_stream(b'\n').unwrap();
            let mut sent = 0;
            loop {
                let part = reply.packet_in(size, WINDOW);
                let end = (sent + size).min(expected.len());
                assert_eq!(part, &expected[sent..end], "{name} size {size} at {sent}");
                let short = part.len() < size;
                assert!(reply.out.len <= WINDOW);
                if short {
                    break;
                }
                sent = end;
            }
        }
    }
}

#[test]
fn cancelled_compact_readback_does_not_leak_into_the_next_response() {
    let mut focus = Focus::default();
    for (index, byte) in focus.model.settings.macros.iter_mut().enumerate() {
        *byte = index as u8;
    }
    let expected = send(&mut focus, b"macros.map").to_vec();
    for cut in 0..=expected.len().div_ceil(64) {
        for byte in b"macros.map" {
            assert!(focus.push_stream(*byte).is_none());
        }
        {
            let mut reply = focus.push_stream(b'\n').unwrap();
            for packet in expected.chunks(64).take(cut) {
                assert_eq!(reply.packet_in(64, WINDOW), packet);
            }
        }
        for byte in b"macros.map 1 2 3" {
            assert!(focus.push_stream(*byte).is_none());
        }
        focus.reset_line();
        assert_eq!(send(&mut focus, b"macros.memory"), b"2048 \r\n.\r\n");
        for byte in b"macros.map" {
            assert!(focus.push_stream(*byte).is_none());
        }
        let mut reply = focus.push_stream(b'\n').unwrap();
        let mut sent = 0;
        for size in [1, 64, 3, 63, 32].into_iter().cycle() {
            let end = (sent + size).min(expected.len());
            let packet = reply.packet_in(size, WINDOW);
            assert_eq!(packet, &expected[sent..end]);
            if packet.len() < size {
                break;
            }
            sent = end;
        }
    }
}

#[cfg(feature = "spi-diagnostics")]
#[test]
fn spi_snapshot_is_read_only_and_retains_first_contact() {
    use crate::{diagnostics, wired::Port};
    let mut focus = Focus::default();
    diagnostics::clock(1, 1, 65536, true, 3);
    let trace = diagnostics::port(Port::One);
    trace.armed(true);
    trace.end(Some(2), 1);
    trace.end(None, 65538);
    trace.slot(true, None, false);
    trace.slot(false, Some(dygma_protocol::Side::Left), true);
    trace.expired();
    trace.sample(16);
    let expected = b"1 1 1 256 1 3 2 2 2 65535 1 1 1 1 1 2 16 0 0 0 0 0 0 0 0 0 0 0 \r\n.\r\n";
    assert_eq!(send(&mut focus, b"hardware.spi"), expected);
    assert_eq!(send(&mut focus, b"hardware.spi 0"), b"\r\n.\r\n");
    assert_eq!(send(&mut focus, b"hardware.spi"), expected);
    focus.set_spi_sampler(|| {
        crate::diagnostic_wire::Live::from([0xabcdef, 45, 1, 1, 65536, 1, u32::MAX, 123])
    });
    assert_eq!(send(&mut focus, b"hardware.spi 0"), b"\r\n.\r\n");
    let reply = send(&mut focus, b"hardware.spi");
    assert!(reply.starts_with(b"2 "));
    assert_eq!(
        &reply[1..expected.len() - 5],
        &expected[1..expected.len() - 5]
    );
    assert_eq!(
        &reply[expected.len() - 5..],
        concat!(
            "52719 171 45 0 1 0 1 0 0 1 1 0 65535 65535 123 0 ",
            "0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 1 0 ",
            "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 \r\n.\r\n"
        )
        .as_bytes()
    );
}

#[cfg(feature = "first-save")]
#[test]
fn first_save_requires_an_exact_confirmation_and_never_resumes_on_reset() {
    use image::SaveState;
    let mut f = Focus::default();
    assert_eq!(
        send(&mut f, b"settings.save confirm"),
        b"disabled \r\n.\r\n"
    );
    f.save_state = SaveState::Ready;
    for line in [
        b"settings.save".as_slice(),
        b"settings.save 1",
        b"settings.save  confirm",
        b"settings.save confirm ",
        b"settings.save confirm\0",
        b"settings.save confirm\rX",
        b"settings.save CONFIRM",
        b"bootloader.reboot confirm",
    ] {
        send(&mut f, line);
        assert_eq!(f.save_state, SaveState::Ready);
    }
    for &byte in b"settings.save " {
        f.push(byte);
    }
    f.reset_line();
    send(&mut f, b"confirm");
    assert_eq!(f.save_state, SaveState::Ready);
    assert_eq!(
        send(&mut f, b"settings.save confirm\r"),
        b"pending \r\n.\r\n"
    );
    f.reset_line();
    assert_eq!(send(&mut f, b"settings.save confirm"), b"failed \r\n.\r\n");
}

#[cfg(feature = "key-confirm")]
#[test]
fn reboot_requires_one_fresh_press_in_the_same_window_and_session() {
    use crate::wired::Port;
    let gate = boot_key::BootKey::default();
    let mut focus = Focus::default();
    let send = |focus: &mut Focus, line: &str, now| {
        for byte in line.bytes() {
            assert!(focus.push_keyed(byte, &gate, || now).is_none());
        }
        focus
            .push_keyed(b'\n', &gate, || now)
            .unwrap()
            .next_packet(64)
            .to_vec()
    };
    let sample = |port, mut bits, now| {
        gate.sample(port, &mut bits, || now);
        bits
    };
    let left = Some(Port::Two);
    let arm = "bootloader.reboot arm";
    let confirm = "bootloader.reboot confirm";
    assert!(send(&mut focus, arm, 0).starts_with(b"unavailable "));
    focus.set_bootloader_available(true);
    assert!(send(&mut focus, arm, 0).starts_with(b"unavailable "));
    assert_eq!(sample(left, 3, 1), 3);
    assert!(send(&mut focus, arm, 2).starts_with(b"unavailable "));
    sample(left, 0, 3);
    for reason in 0..5 {
        assert!(send(&mut focus, arm, 4).starts_with(b"waiting "));
        assert_eq!(sample(left, 3, 5), 2);
        match reason {
            0 => gate.cancel(),
            1 => {
                sample(None, 0, 6);
                sample(left, 0, 7);
            }
            2 => assert!(send(&mut focus, arm, 6).starts_with(b"unavailable ")),
            3 => {
                send(&mut focus, confirm, 30004);
            }
            _ => {
                send(&mut focus, "bootloader.reboot confirm ", 6);
                assert!(!focus.take_bootloader_request());
                assert_eq!(send(&mut focus, confirm, 30003), END);
                assert!(focus.take_bootloader_request());
            }
        }
        assert!(send(&mut focus, confirm, 30005).starts_with(b"unavailable "));
        assert!(!focus.take_bootloader_request());
        if reason != 1 {
            assert_eq!(sample(left, 3, 30006), 2);
        }
        sample(left, 0, 30007);
    }
}

mod typed {
    use super::*;
    extern crate std;
    use std::{format, string::String, vec::Vec};

    fn line(name: &str, values: &[u16]) -> Vec<u8> {
        let mut text = String::from(name);
        for v in values {
            text.push_str(&format!(" {v}"));
        }
        text.into_bytes()
    }

    fn same(a: &Model, b: &Model) {
        assert_eq!(a.custom, b.custom);
        assert_eq!(a.transparency, b.transparency);
        assert_eq!(a.role_end, b.role_end);
        assert_eq!(a.settings.superkeys, b.settings.superkeys);
        assert_eq!(a.settings.macros, b.settings.macros);
        assert_eq!(a.settings.palette, b.settings.palette);
        assert_eq!(a.settings.colors, b.settings.colors);
        assert_eq!(a.settings.combos, b.settings.combos);
        assert_eq!(a.settings.mode, b.settings.mode);
        for i in 0..Model::scalar_count() {
            assert_eq!(a.scalar(i), b.scalar(i), "{:?}", Model::scalar_info(i));
        }
        let flags = |m: &Model| {
            [
                m.keymap_dirty,
                m.combo_dirty,
                m.role_map_dirty,
                m.role_dirty,
                m.pointer_dirty,
                m.idle_dirty,
                m.shift_dirty,
                m.macro_dirty,
                m.lighting.palette,
                m.lighting.colors,
                m.lighting.brightness,
                m.lighting.mode,
                m.remap_remaining.is_some(),
            ]
        };
        assert_eq!(flags(a), flags(b));
    }

    #[test]
    fn scalars_match_focus_writes_and_reject_out_of_range() {
        for i in 0..Model::scalar_count() {
            let (name, min, max) = Model::scalar_info(i).unwrap();
            let max = if name == "wireless.rf.power" { 2 } else { max };
            for value in [min, max, min + (max - min) / 2] {
                let mut focus = Focus::default();
                let reply = send(&mut focus, &line(name, &[value])).to_vec();
                if reply.starts_with(b"false") {
                    continue;
                }
                let mut typed = Model::default();
                typed.set_scalar(i, value, 0).unwrap();
                same(&focus.model, &typed);
            }
            if max < u16::MAX {
                assert_eq!(
                    Model::default().set_scalar(i, max + 1, 0),
                    Err(Rejected),
                    "{name}"
                );
            }
        }
        assert_eq!(
            Model::default().set_scalar(Model::scalar_count(), 0, 0),
            Err(Rejected)
        );
    }

    #[test]
    fn keys_written_in_chunks_match_one_keymap_line() {
        let keys: Vec<u16> = (0..120u16)
            .map(|i| match i % 9 {
                0 => roles::SUPER + i % 7,
                4 => 53980,
                _ => 4 + i % 60,
            })
            .collect();
        let mut focus = Focus::default();
        send(&mut focus, &line("superkeys.map", &[8, 224, 1, 1, 1, 1]));
        send(&mut focus, &line("keymap.custom", &keys));
        let mut typed = Model::default();
        typed.set_superkeys(0, &[8, 224, 1, 1, 1, 1]).unwrap();
        for (n, chunk) in keys.chunks(31).enumerate() {
            typed.set_keys(n * 31, chunk).unwrap();
        }
        while focus.remap_step() {}
        while typed.remap_step() {}
        same(&focus.model, &typed);
        assert_eq!(typed.set_keys(799, &[1, 2]), Err(Rejected));
    }

    fn configured() -> Focus {
        let mut focus = Focus::default();
        send(
            &mut focus,
            &line("superkeys.map", &[8, 224, 1, 1, 1, 1, 5, 225, 1, 1, 1, 1]),
        );
        let keys: Vec<u16> = (0..800u16)
            .map(|i| match i % 11 {
                0 => roles::SUPER + i % 5,
                3 => 53980,
                7 => 65535,
                _ => 4 + i % 60,
            })
            .collect();
        send(&mut focus, &line("keymap.custom", &keys));
        let macros: Vec<u16> = (0..2048).map(|i| (i * 7) % 256).collect();
        send(&mut focus, &line("macros.map", &macros));
        send(
            &mut focus,
            &line("palette", &(0..64).map(|i| i * 3).collect::<Vec<_>>()),
        );
        send(
            &mut focus,
            &line(
                "colormap.map",
                &(0..1780).map(|i| i % 16).collect::<Vec<_>>(),
            ),
        );
        send(
            &mut focus,
            &line("combos.map", &[0, 1, 2, 255, 255, 255, 255, 4, 5]),
        );
        send(&mut focus, b"led.mode 4");
        send(&mut focus, b"mouse.speedLimit 90");
        send(&mut focus, b"keymap.onlyCustom 1");
        send(&mut focus, b"hardware.keyscanInterval 9");
        while focus.remap_step() {}
        focus.model.set_layer_name(2, "Gaming").unwrap();
        focus
    }

    #[test]
    fn records_round_trip_the_configured_model() {
        let focus = configured();
        let mut record = std::vec![0u8; MAX_RECORD];
        let len = focus.model.encode_record(&mut record).unwrap();
        assert!(len <= MAX_RECORD && len.is_multiple_of(4), "{len}");
        let mut loaded = Model::decode_record(&record[..len]).unwrap();
        while loaded.remap_step() {}
        assert_eq!(loaded.custom, focus.model.custom);
        assert_eq!(loaded.transparency, focus.model.transparency);
        assert_eq!(loaded.settings.superkeys, focus.model.settings.superkeys);
        assert_eq!(loaded.settings.macros, focus.model.settings.macros);
        assert_eq!(loaded.settings.palette, focus.model.settings.palette);
        assert_eq!(loaded.settings.colors, focus.model.settings.colors);
        assert_eq!(loaded.settings.combos, focus.model.settings.combos);
        assert_eq!(loaded.settings.mode, 4);
        assert_eq!(loaded.only_custom, focus.model.only_custom);
        assert_eq!(loaded.keyscan, 9);
        assert_eq!(loaded.layer_name(2), Some("Gaming"));
        assert_eq!(loaded.layer_name(0), Some(""));
        for i in 0..Model::scalar_count() {
            assert_eq!(loaded.scalar(i), focus.model.scalar(i));
        }
        let mut again = std::vec![0u8; MAX_RECORD];
        let len2 = loaded.encode_record(&mut again).unwrap();
        assert_eq!(&again[..len2], &record[..len]);
    }

    #[test]
    fn records_skip_unknown_sections_and_keep_defaults_for_bad_values() {
        let focus = configured();
        let mut record = std::vec![0u8; MAX_RECORD + 16];
        let len = focus.model.encode_record(&mut record[8..]).unwrap();
        record[..8].copy_from_slice(&[0x99, 0x7f, 3, 0, 1, 2, 3, 0]);
        let loaded = Model::decode_record(&record[..len + 8]).unwrap();
        assert_eq!(loaded.settings.macros, focus.model.settings.macros);
        let limit = Model::scalar_count();
        let mut bad = std::vec![0u8; 4 + limit * 2];
        bad[..2].copy_from_slice(&7u16.to_le_bytes());
        bad[2..4].copy_from_slice(&((limit * 2) as u16).to_le_bytes());
        bad[4..].fill(0xff);
        let loaded = Model::decode_record(&bad).unwrap();
        for i in 0..limit {
            let (_, _, max) = Model::scalar_info(i).unwrap();
            let expected = if max == u16::MAX {
                u16::MAX
            } else {
                Model::default().scalar(i).unwrap()
            };
            assert_eq!(
                loaded.scalar(i),
                Some(expected),
                "{:?}",
                Model::scalar_info(i)
            );
        }
        assert!(Model::decode_record(&record[..len + 8 - 2]).is_err());
    }

    #[test]
    fn layer_names_are_bounded_utf8() {
        let mut model = Model::default();
        assert!(model.set_layer_name(0, "Ångström layer").is_ok());
        assert_eq!(model.layer_name(0), Some("Ångström layer"));
        assert_eq!(model.set_layer_name(0, &"x".repeat(25)), Err(Rejected));
        assert_eq!(model.set_layer_name(10, "x"), Err(Rejected));
        assert_eq!(model.set_layer_name(1, "a\0b"), Err(Rejected));
    }

    #[test]
    fn tables_match_focus_writes() {
        let mut focus = Focus::default();
        let mut typed = Model::default();
        let macros: Vec<u16> = (0..300).map(|i| i % 256).collect();
        send(&mut focus, &line("macros.map", &macros));
        typed
            .set_macros(0, &macros.iter().map(|&v| v as u8).collect::<Vec<_>>())
            .unwrap();
        let palette: Vec<u16> = (0..64).map(|i| (i * 3) % 256).collect();
        send(&mut focus, &line("palette", &palette));
        typed
            .set_palette(0, &palette.iter().map(|&v| v as u8).collect::<Vec<_>>(), 0)
            .unwrap();
        let colors: Vec<u16> = (0..178).map(|i| i % 16).collect();
        send(&mut focus, &line("colormap.map", &colors));
        typed
            .set_colors(0, &colors.iter().map(|&v| v as u8).collect::<Vec<_>>(), 0)
            .unwrap();
        let combos = [0, 1, 2, 255, 255, 255, 255, 4, 5];
        send(&mut focus, &line("combos.map", &combos));
        typed.set_combos(&combos).unwrap();
        send(&mut focus, b"led.mode 3");
        typed.set_mode(3, 0).unwrap();
        same(&focus.model, &typed);
        assert_eq!(typed.set_mode(11, 0), Err(Rejected));
        assert_eq!(typed.set_macros(2047, &[1, 2]), Err(Rejected));
    }
}
