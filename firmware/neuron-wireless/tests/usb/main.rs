mod lighting;
mod persistence;
mod rf;
mod sockets;
mod support;
mod typing;

use defy_core::hid::SystemControl;
use embassy_usb::driver::Event;
use neuron_wireless::{Events, Usb};
use std::{
    pin::{Pin, pin},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Wake, Waker},
};
use support::{Io, MockDriver};

#[derive(Default)]
struct Ready(AtomicBool);

impl Wake for Ready {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn drain(mut task: Pin<&mut impl Future>) {
    let ready = Arc::new(Ready::default());
    let waker = Waker::from(ready.clone());
    let mut cx = Context::from_waker(&waker);
    for _ in 0..256 {
        assert!(task.as_mut().poll(&mut cx).is_pending());
        if !ready.0.swap(false, Ordering::Relaxed) {
            return;
        }
    }
    panic!("executor did not quiesce");
}

fn session(test: impl FnOnce(&Io, &Events, &mut dyn FnMut())) {
    session_with(None, test);
}

fn session_with(
    focus: Option<&mut dyn neuron_wireless::FocusReplay>,
    test: impl FnOnce(&Io, &Events, &mut dyn FnMut()),
) {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0x89abcdef, 0x1234567], &events, &io);
    if let Some(focus) = focus {
        device.set_replay_focus(focus);
    }
    let mut usb = pin!(device.run(driver));
    let mut poll = || drain(usb.as_mut());
    configure(&io, &mut poll);
    test(&io, &events, &mut poll);
}

fn configure(io: &Io, poll: &mut dyn FnMut()) {
    configure_layer(io, poll, 0);
}

fn configure_layer(io: &Io, poll: &mut dyn FnMut(), layer: u8) {
    io.set_vbus(true);
    poll();
    assert!(io.power_available());
    io.event(Event::Reset);
    mount(io, poll);
    initial_layer_reports(io, layer);
}

fn address_and_configure(io: &Io, poll: &mut dyn FnMut()) {
    mount(io, poll);
    released(io);
}

fn mount(io: &Io, poll: &mut dyn FnMut()) {
    io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
    io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
    poll();
    assert_eq!(io.control(), Some(Ok(vec![])));
    assert_eq!(io.control(), Some(Ok(vec![])));
}

fn initial_reports(io: &Io) {
    initial_layer_reports(io, 0);
}

fn initial_layer_reports(io: &Io, layer: u8) {
    release_reports(io);
    let mut initial = [0; 64];
    initial[..4].copy_from_slice(&[5, 0xaa, 2, layer]);
    assert_eq!(io.recv(0x83).unwrap(), initial);
    assert_eq!(io.recv(0x83), None);
}

fn released(io: &Io) {
    release_reports(io);
    assert_eq!(io.recv(0x83), None);
}

fn release_reports(io: &Io) {
    for (id, len) in [(1, 30), (3, 9), (2, 6), (4, 2)] {
        let mut report = vec![0; len];
        report[0] = id;
        assert_eq!(io.recv(0x83), Some(report));
    }
}

#[test]
fn descriptors_match_stock_except_embassy_hid_metadata() {
    session(|io, _, poll| {
        let mut descriptor = |recipient, kind, index, interface| {
            io.setup(
                [
                    recipient,
                    6,
                    index,
                    kind,
                    interface,
                    if kind == 3 { 4 } else { 0 },
                    255,
                    0,
                ],
                &[],
            );
            poll();
            io.control().unwrap().unwrap()
        };
        let stock = include_bytes!("../../../../fixtures/defy-usb/descriptors.bin");
        assert_eq!(descriptor(0x80, 1, 0, 0), &stock[..18]);
        let mut config = stock[18..].to_vec();
        config[2] = 108;
        config[86] = 0x10;
        config.splice(75..75, [8, 11, 2, 1, 3, 0, 0, 0]);
        assert_eq!(descriptor(0x80, 2, 0, 0), config);
        assert_eq!(descriptor(0x81, 0x21, 0, 2), &config[92..101]);
        assert_eq!(
            descriptor(0x81, 0x22, 0, 2),
            include_bytes!("../../../../fixtures/defy-usb/report_descriptor.bin")
        );
        for (index, expected) in [
            (1, "DYGMA"),
            (2, "DEFY"),
            (3, "0123456789ABCDEF"),
            (4, "TinyUSB Serial"),
        ] {
            let data = descriptor(0x80, 3, index, 9);
            assert_eq!(
                &data[2..],
                expected
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>()
            );
        }
    });
}

#[test]
fn hid_input_and_control_outputs() {
    session(|io, events, poll| {
        io.setup([0x21, 9, 1, 2, 2, 0, 2, 0], &[1, 7]);
        io.setup([0x21, 9, 5, 2, 2, 0, 2, 0], &[1, 0]);
        io.setup([0x21, 9, 5, 2, 2, 0, 64, 0], &[5; 64]);
        poll();
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), Some(Err(())));
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(events.leds(), 7);
        assert_eq!(events.take_raw(), Some([5; 63]));
        assert_eq!(events.take_raw(), None);
        assert!(events.mouse(1, -2, 3, 0, 1));
        assert!(events.system(SystemControl::Sleep));
        assert!(events.raw(&[6; 63]));
        poll();
        assert_eq!(io.recv(0x83).unwrap(), [2, 1, 254, 3, 0, 1]);
        assert_eq!(io.recv(0x83).unwrap(), [4, 2]);
        let mut raw = [6; 64];
        raw[0] = 5;
        assert_eq!(io.recv(0x83).unwrap(), raw);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn suspend_and_unplug_drop_stale_input_and_partial_focus_commands() {
    session(|io, events, poll| {
        io.send(1, b"hardware.");
        poll();
        io.send(1, b"version\r\n");
        poll();
        assert_eq!(io.recv(0x82).unwrap(), b"Defy-wireless \r\n.\r\n");
        assert!(events.mouse(1, 1, 0, 0, 0));
        io.event(Event::Suspend);
        poll();
        assert!(!events.online());
        assert!(!events.system(SystemControl::Sleep));
        io.event(Event::Resume);
        poll();
        released(io);
        io.send(1, b"hardware.");
        poll();
        io.set_vbus(false);
        poll();
        assert!(!events.online());
        io.set_vbus(true);
        poll();
        io.event(Event::Reset);
        address_and_configure(io, poll);
        io.send(1, b"version\n");
        poll();
        assert_eq!(
            io.recv(0x82).unwrap(),
            concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes()
        );
    });
}

#[test]
fn saturated_queue_releases_before_resending_held_volume() {
    session(|io, events, poll| {
        let mut matrix = defy_core::Matrix::default();
        matrix.update(dygma_protocol::Side::Left, [0, 64, 0, 0, 0]);
        for _ in 0..8000 / 7 {
            assert!(events.mouse(1, 0, 0, 0, 0));
        }
        assert!(!events.mouse(0, 0, 0, 0, 0));
        events.scan(&matrix);
        poll();
        assert_eq!(io.recv(0x83).unwrap(), [&[1][..], &[0; 29]].concat());
        assert_eq!(io.recv(0x83).unwrap(), [3, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(io.recv(0x83).unwrap(), [2, 0, 0, 0, 0, 0]);
        assert_eq!(io.recv(0x83).unwrap(), [4, 0]);
        assert_eq!(io.recv(0x83).unwrap(), [3, 0xe9, 0, 0, 0, 0, 0, 0, 0]);
        matrix.release(dygma_protocol::Side::Left);
        events.scan(&matrix);
        poll();
        assert_eq!(io.recv(0x83).unwrap(), [3, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn cdc_flood_and_hid_make_progress_one_reply_per_turn() {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0; 2], &events, &io);
    let mut usb = pin!(device.run(driver));
    configure(&io, &mut || drain(usb.as_mut()));

    io.send(1, &[b'\n'; 64]);
    for n in 1..=4 {
        assert!(events.mouse(0, n, 0, 0, 0));
    }
    let ready = Arc::new(Ready::default());
    let waker = Waker::from(ready.clone());
    let mut cx = Context::from_waker(&waker);
    for n in 1..=64 {
        assert!(usb.as_mut().poll(&mut cx).is_pending());
        if n < 64 {
            assert!(ready.0.swap(false, Ordering::Relaxed));
        }
        assert_eq!(io.recv(0x82).unwrap(), b"\r\n.\r\n");
        assert_eq!(io.recv(0x82), None);
        if n <= 4 {
            assert_eq!(io.recv(0x83).unwrap(), [2, 0, n, 0, 0, 0]);
        }
        assert_eq!(io.recv(0x83), None);
    }
}

fn request(io: &Io, poll: &mut dyn FnMut(), line: &str) -> Vec<u8> {
    for chunk in line.as_bytes().chunks(64) {
        io.send(1, chunk);
        poll();
    }
    let mut data = Vec::new();
    while let Some(packet) = io.recv(0x82) {
        data.extend_from_slice(&packet);
    }
    assert!(data.ends_with(b"\r\n.\r\n"));
    data.truncate(data.len() - 5);
    assert!(!data.windows(5).any(|w| w == b"\r\n.\r\n"));
    data
}

#[test]
fn focus_transfers_full_tables_and_drives_the_keyboard_across_resets() {
    session(|io, events, poll| {
        assert_eq!(
            request(io, poll, "hardware.chip_id\n"),
            b"0123456789ABCDEF "
        );
        let bytes = "255 ".repeat(2048);
        request(io, poll, &format!("macros.map {bytes}\n"));
        assert_eq!(request(io, poll, "macros.map\n"), bytes.as_bytes());
        let keys = format!("4 {}", "0 ".repeat(799));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "keymap.onlyCustom 1\n");
        io.send(1, b"keymap.onlyCustom 0");
        poll();
        io.set_vbus(false);
        poll();
        io.set_vbus(true);
        poll();
        io.event(Event::Reset);
        address_and_configure(io, poll);
        assert_eq!(request(io, poll, "keymap.onlyCustom\n"), b"1 ");
        assert_eq!(request(io, poll, "keymap.custom\n"), keys.as_bytes());
        let mut matrix = defy_core::Matrix::default();
        matrix.update(dygma_protocol::Side::Left, [1, 0, 0, 0, 0]);
        events.scan(&matrix);
        poll();
        let mut expected = [0; 30];
        expected[0] = 1;
        expected[2] = 1 << 4;
        assert_eq!(io.recv(0x83).unwrap(), expected);
    });
}

fn macro_scan(io: &Io, events: &Events, poll: &mut dyn FnMut(), now: u32, expected: Option<u8>) {
    events.tick(now);
    events.scan(&defy_core::Matrix::default());
    poll();
    if let Some(bits) = expected {
        let mut report = [0; 30];
        report[0] = 1;
        report[2] = bits;
        assert_eq!(io.recv(0x83).unwrap(), report);
    }
    assert_eq!(io.recv(0x83), None);
}

#[test]
fn cdc_macro_trigger_observes_wait_and_releases_on_map_replacement() {
    session(|io, events, poll| {
        request(io, poll, "macros.map 8 4 0 6 5 2 0 10 7 5 0 0\n");
        request(io, poll, "macros.trigger 1\n");
        macro_scan(io, events, poll, 1, Some(1 << 5));
        macro_scan(io, events, poll, 2, None);
        assert_eq!(request(io, poll, "macros.memory\n"), b"2048 ");
        macro_scan(io, events, poll, 11, None);
        macro_scan(io, events, poll, 12, Some(0));
        macro_scan(io, events, poll, 13, None);
        request(io, poll, "macros.trigger 1\n");
        macro_scan(io, events, poll, 14, Some(1 << 5));
        request(io, poll, "macros.map 8 6 0 0\n");
        macro_scan(io, events, poll, 15, Some(0));
        request(io, poll, "macros.trigger 0\n");
        macro_scan(io, events, poll, 16, Some(1 << 6));
        macro_scan(io, events, poll, 17, Some(0));
    });
}

#[test]
fn cdc_mapped_macro_stops_on_usb_reset_and_requires_another_press() {
    session(|io, events, poll| {
        request(io, poll, "macros.map 6 4 2 0 10 8 5 0 0\n");
        let keys = format!("53852 {}", "0 ".repeat(799));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        request(io, poll, "keymap.onlyCustom 1\n");
        let mut matrix = defy_core::Matrix::default();
        matrix.update(dygma_protocol::Side::Left, [1, 0, 0, 0, 0]);
        events.scan(&matrix);
        macro_scan(io, events, poll, 1, Some(1 << 4));
        io.event(Event::Reset);
        address_and_configure(io, poll);
        for t in [2, 12, 13, 14] {
            macro_scan(io, events, poll, t, None);
        }
        events.scan(&matrix);
        macro_scan(io, events, poll, 15, Some(1 << 4));
    });
}

#[test]
#[ignore = "requires the local Bazecor export via DYGMA_BACKUP"]
fn private_backup_over_emulated_cdc() {
    let document = private_export();
    let (mut writer, pages) = persistence::start();
    let mut backup = Vec::new();
    session_with(Some(&mut writer.focus), |io, _, poll| {
        backup = restore_private(&document, io, poll);
        io.event(Event::Reset);
        address_and_configure(io, poll);
        check_backup(io, poll, &backup, false);
        assert_eq!(io.recv(0x83), None);
    });
    sockets::journal::interrupted_restores(&backup);
    let mut boot = persistence::reboot(writer, pages);
    session_with(Some(&mut boot), |io, _, poll| {
        check_backup(io, poll, &backup, true);
    });
}

fn private_export() -> serde_json::Value {
    let path = std::env::var_os("DYGMA_BACKUP").expect("set DYGMA_BACKUP");
    let bytes = std::fs::read(path).expect("cannot read export");
    serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("invalid export"))
}

fn restore_private<'a>(
    document: &'a serde_json::Value,
    io: &Io,
    poll: &mut dyn FnMut(),
) -> Vec<(&'a str, &'a str)> {
    let mut backup = Vec::new();
    let help = request(io, poll, "help\n");
    let help = std::str::from_utf8(&help).unwrap();
    let mut seen = std::collections::HashSet::new();
    for item in document["backup"].as_array().expect("missing settings") {
        let name = item["command"].as_str().expect("missing command");
        if name == "wireless.rf.syncPairing" {
            continue;
        }
        assert!(help.lines().any(|line| line == name) && seen.insert(name));
        let data = item["data"].as_str().expect("missing data").trim();
        assert!(data.split(' ').all(|token| token.parse::<u16>().is_ok()));
        backup.push((name, data));
    }
    let legacy = backup.len() == 35;
    let expected = defy_core::focus::image::backup_commands()
        .filter(|name| {
            !legacy
                || !["combos.", "capsword.", "autoshift."]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
        })
        .collect::<std::collections::HashSet<_>>();
    assert!(seen == expected, "unexpected private backup command set");
    let index = |name| backup.iter().position(|(cmd, _)| *cmd == name).unwrap();
    let (keys, supers) = (index("keymap.custom"), index("superkeys.map"));
    if supers > keys {
        let item = backup.remove(supers);
        backup.insert(keys, item);
    }
    for (name, data) in &backup {
        request(io, poll, &format!("{name} {data}\n"));
    }
    request(io, poll, "led.mode 0\n");
    backup
}

fn check_backup(io: &Io, poll: &mut dyn FnMut(), backup: &[(&str, &str)], cold: bool) {
    for &(name, data) in backup {
        let reply = request(io, poll, &format!("{name}\n"));
        let raw = std::str::from_utf8(&reply).unwrap();
        let expected = if cold && name == "wireless.rf.channelHop" {
            "0"
        } else {
            data
        };
        let number = |token: &str| token.parse::<u16>().expect("invalid decimal field");
        assert!(
            raw.trim()
                .split(' ')
                .map(number)
                .eq(expected.split(' ').map(number)),
            "readback mismatch for {name}"
        );
    }
}

#[test]
fn cdc_pointer_bindings_drag_repeat_and_release() {
    session(|io, events, poll| {
        request(
            io,
            poll,
            &format!("keymap.custom {} {} {}\n", 0x5041, 0x5008, "0 ".repeat(798)),
        );
        request(io, poll, "keymap.onlyCustom 1\n");
        request(io, poll, "mouse.speed 112\n");
        request(io, poll, "mouse.speedDelay 4\n");
        let mut matrix = defy_core::Matrix::default();
        matrix.update(dygma_protocol::Side::Left, [3, 0, 0, 0, 0]);
        events.scan(&matrix);
        poll();
        assert_eq!(io.recv(0x83).unwrap(), [2, 1, 0, 0, 0, 0]);
        events.tick(4);
        poll();
        assert_eq!(io.recv(0x83), None);
        events.tick(5);
        poll();
        assert_eq!(io.recv(0x83).unwrap(), [2, 1, 7, 0, 0, 0]);
        events.scan(&defy_core::Matrix::default());
        poll();
        assert_eq!(io.recv(0x83).unwrap(), [2, 0, 0, 0, 0, 0]);
        events.tick(12);
        poll();
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn rejected_half_writes_preserve_cdc_framing_across_fragments_and_reset() {
    session(|io, _, poll| {
        let mut packet = b"upgrade.keyscanner.sendWrite ".to_vec();
        packet.extend_from_slice(&0x2000u32.to_le_bytes());
        packet.extend_from_slice(&256u32.to_le_bytes());
        let data_start = packet.len();
        packet.extend_from_slice(b"\nmouse.speed 99\nbootloader.reboot confirm\n");
        packet.resize(data_start + 256 + 4, 10);
        for chunk in packet.chunks(13) {
            io.send(1, chunk);
            poll();
        }
        assert_eq!(io.recv(0x82).unwrap(), b"false \r\n.\r\n");
        assert_eq!(request(io, poll, "mouse.speed\n"), b"1 ");
        io.send(1, &packet[..56]);
        poll();
        assert_eq!(io.recv(0x82), None);
        io.event(Event::Reset);
        address_and_configure(io, poll);
        assert_eq!(
            request(io, poll, "upgrade.keyscanner.isConnected 1\n"),
            b"false "
        );
        assert_eq!(request(io, poll, "mouse.speed\n"), b"1 ");
    });
}

#[test]
fn interrupted_layer_state_reply_only_resynchronises_the_final_layer() {
    session(|io, _, poll| {
        io.limit_in(0x82, 0);
        io.send(1, b"layer.state 1 1 0 1\n");
        poll();
        assert_eq!(io.recv(0x83), None);
        io.event(Event::Reset);
        poll();
        io.limit_in(0x82, 4);
        mount(io, poll);
        release_reports(io);
        let mut expected = [0; 64];
        expected[..4].copy_from_slice(&[5, 0xaa, 2, 3]);
        assert_eq!(io.recv(0x83).unwrap(), expected);
        assert_eq!(io.recv(0x83), None);
        assert_eq!(request(io, poll, "layer.isActive 3\n"), b"true ");
    });
}

#[test]
fn full_hid_pipe_refuses_partial_records_and_wraps_in_order() {
    session(|io, events, poll| {
        io.limit_in(0x83, 0);
        assert!(events.system(SystemControl::Sleep));
        poll();
        for id in 0..123 {
            assert!(events.raw(&[id; 63]));
        }
        assert!(!events.mouse(1, 0, 0, 0, 0));
        assert!(events.system(SystemControl::WakeUp));
        assert!(!events.system(SystemControl::Released));
        io.limit_in(0x83, 1);
        poll();
        assert_eq!(io.recv(0x83).unwrap(), SystemControl::Sleep.report());
        assert!(events.raw(&[123; 63]));
        for id in 0..=123 {
            if id == 123 {
                poll();
                assert_eq!(io.recv(0x83).unwrap(), SystemControl::WakeUp.report());
            }
            poll();
            let mut expected = [id; 64];
            expected[0] = 5;
            assert_eq!(io.recv(0x83).unwrap(), expected);
        }
        poll();
        assert_eq!(io.recv(0x83), None);
    });
}
