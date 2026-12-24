mod commands;
mod config;
mod lighting;
mod rf;
mod sockets;
mod typing;
mod webusb;

use usb_sim as support;

pub(crate) use commands::request;
use commands::{PARTIAL, QUERY, config_events, incoming, partial, query, rest};
pub(crate) use config_protocol::Event as ConfigEvent;

use dygma_neuron_wireless::{Events, Usb};
use embassy_usb::driver::Event;
use hid_reports::SystemControl;
use std::pin::pin;
use support::{Io, MockDriver, Ready, drain};

fn shortcut_settings() -> keyboard_settings::Configuration {
    let mut settings = keyboard_settings::Configuration::new();
    let model = settings.model_mut();
    model.set_keys(64, &[0xe0]).unwrap();
    model.set_keys(29, &[19]).unwrap();
    model.set_keys(22, &[0x5ce9]).unwrap();
    settings
}

fn session(test: impl FnOnce(&Io, &Events, &mut dyn FnMut())) {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0x89abcdef, 0x1234567], &events, &io);
    let mut settings = crate::shortcut_settings();
    let mut usb = pin!(device.run_with(driver, &mut settings));
    let mut poll = || drain(usb.as_mut());
    configure(&io, &mut poll);
    test(&io, &events, &mut poll);
}

fn configure(io: &Io, poll: &mut dyn FnMut()) {
    configure_layer(io, poll, 0);
}

fn configure_layer(io: &Io, poll: &mut dyn FnMut(), layer: u8) {
    commands::clear_events();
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
    released(io);
    assert_eq!(config_events(io), [ConfigEvent::Layer(layer)]);
}

fn released(io: &Io) {
    release_reports(io);
    assert_eq!(io.recv(0x81), None);
}

fn release_reports(io: &Io) {
    for (id, len) in [(1, 30), (3, 9), (2, 6), (4, 2)] {
        let mut report = vec![0; len];
        report[0] = id;
        assert_eq!(io.recv(0x81), Some(report));
    }
}

#[test]
fn descriptors_keep_stock_identity_with_keyboard_and_configuration_interfaces() {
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
        let stock = dygma_device::defy::usb::DESCRIPTORS;
        assert_eq!(descriptor(0x80, 1, 0, 0), &stock[..18]);
        let keyboard = &dygma_device::defy::usb::REPORT_DESCRIPTOR[..200];
        let report = config_protocol::REPORT_DESCRIPTOR.len() as u8;
        let mut config = vec![9, 2, 113, 0, 3, 1, 0, 0xe0, 0xfa];
        config.extend_from_slice(&[8, 11, 0, 1, 3, 0, 0, 0]);
        config.extend_from_slice(&[9, 4, 0, 0, 1, 3, 0, 0, 0]);
        config.extend_from_slice(&[9, 33, 0x10, 1, 0, 1, 34, 200, 0]);
        config.extend_from_slice(&[7, 5, 0x81, 3, 64, 0, 1]);
        config.extend_from_slice(&[8, 11, 1, 1, 3, 0, 0, 0]);
        config.extend_from_slice(&[9, 4, 1, 0, 2, 3, 0, 0, 0]);
        config.extend_from_slice(&[9, 33, 0x10, 1, 0, 1, 34, report, 0]);
        config.extend_from_slice(&[7, 5, 0x82, 3, 64, 0, 1, 7, 5, 0x01, 3, 64, 0, 1]);
        config.extend_from_slice(&[8, 11, 2, 1, 0xff, 0x60, 0x61, 0]);
        config.extend_from_slice(&[9, 4, 2, 0, 2, 0xff, 0x60, 0x61, 0]);
        config.extend_from_slice(&[7, 5, 0x83, 2, 64, 0, 0, 7, 5, 0x02, 2, 64, 0, 0]);
        assert_eq!(config.len(), 113);
        assert_eq!(config[..2], stock[18..20]);
        assert_eq!(config[5..9], stock[23..27]);
        assert_eq!(descriptor(0x80, 2, 0, 0), config);
        assert_eq!(descriptor(0x81, 0x21, 0, 0), &config[26..35]);
        assert_eq!(descriptor(0x81, 0x22, 0, 0), keyboard);
        assert_eq!(descriptor(0x81, 0x21, 0, 1), &config[59..68]);
        assert_eq!(
            descriptor(0x81, 0x22, 0, 1),
            config_protocol::REPORT_DESCRIPTOR
        );
        let product = if cfg!(feature = "ble-config") {
            "Defy"
        } else {
            "Dygma Defy"
        };
        for (index, expected) in [(1, "Dygma"), (2, product), (3, "0123456789ABCDEF")] {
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
        io.setup([0x21, 9, 1, 2, 0, 0, 2, 0], &[1, 7]);
        io.setup([0x21, 9, 5, 2, 0, 0, 64, 0], &[5; 64]);
        poll();
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), Some(Err(())));
        assert_eq!(events.leds(), 7);
        assert!(events.mouse(1, -2, 3, 0, 1));
        assert!(events.system(SystemControl::Sleep));
        poll();
        assert_eq!(io.recv(0x81).unwrap(), [2, 1, 254, 3, 0, 1]);
        assert_eq!(io.recv(0x81).unwrap(), [4, 2]);
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn suspend_and_unplug_drop_stale_input_and_partial_requests() {
    session(|io, events, poll| {
        partial(io);
        poll();
        rest(io);
        poll();
        assert_eq!(incoming(io).replies, [PARTIAL]);
        assert!(events.mouse(1, 1, 0, 0, 0));
        io.event(Event::Suspend);
        poll();
        assert!(!events.online());
        assert!(!events.system(SystemControl::Sleep));
        io.event(Event::Resume);
        poll();
        released(io);
        partial(io);
        poll();
        io.set_vbus(false);
        poll();
        assert!(!events.online());
        io.set_vbus(true);
        poll();
        io.event(Event::Reset);
        address_and_configure(io, poll);
        rest(io);
        query(io);
        poll();
        assert_eq!(incoming(io).replies, [QUERY]);
    });
}

#[test]
fn saturated_queue_releases_before_resending_held_volume() {
    session(|io, events, poll| {
        let mut matrix = dygma_split_link::Matrix::default();
        matrix.update(dygma_protocol::Side::Left, [0, 64, 0, 0, 0]);
        for _ in 0..8000 / 7 {
            assert!(events.mouse(1, 0, 0, 0, 0));
        }
        assert!(!events.mouse(0, 0, 0, 0, 0));
        events.scan(&matrix);
        poll();
        assert_eq!(io.recv(0x81).unwrap(), [&[1][..], &[0; 29]].concat());
        assert_eq!(io.recv(0x81).unwrap(), [3, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(io.recv(0x81).unwrap(), [2, 0, 0, 0, 0, 0]);
        assert_eq!(io.recv(0x81).unwrap(), [4, 0]);
        assert_eq!(io.recv(0x81).unwrap(), [3, 0xe9, 0, 0, 0, 0, 0, 0, 0]);
        matrix.release(dygma_protocol::Side::Left);
        events.scan(&matrix);
        poll();
        assert_eq!(io.recv(0x81).unwrap(), [3, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(io.recv(0x81), None);
    });
}

fn macro_scan(io: &Io, events: &Events, poll: &mut dyn FnMut(), now: u32, expected: Option<u8>) {
    events.tick(now);
    events.scan(&dygma_split_link::Matrix::default());
    poll();
    if let Some(bits) = expected {
        let mut report = [0; 30];
        report[0] = 1;
        report[2] = bits;
        assert_eq!(io.recv(0x81).unwrap(), report);
    }
    assert_eq!(io.recv(0x81), None);
}

#[test]
fn macro_trigger_observes_wait_and_releases_on_map_replacement() {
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
fn mapped_macro_stops_on_usb_reset_and_requires_another_press() {
    session(|io, events, poll| {
        request(io, poll, "macros.map 6 4 2 0 10 8 5 0 0\n");
        let keys = format!("53852 {}", "0 ".repeat(799));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        let mut matrix = dygma_split_link::Matrix::default();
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
    let mut seen = std::collections::HashSet::new();
    for item in document["backup"].as_array().expect("missing settings") {
        let name = item["command"].as_str().expect("missing command");
        let data = item["data"].as_str().expect("missing data").trim();
        // Translate the stock Bazecor export for this replay.
        let name = match name {
            "wireless.rf.syncPairing"
            | "qukeys.holdTimeout"
            | "superkeys.waitfor"
            | "superkeys.repeat"
            | "superkeys.overlap" => continue,
            "superkeys.holdstart" => "tap_hold.hold_ms",
            "superkeys.timeout" => "tap_hold.double_tap_ms",
            "qukeys.overlapThreshold" => "tap_hold.overlap_percent",
            "qukeys.minimumHoldTime" => "tap_hold.minimum_hold_ms",
            "qukeys.minimumPriorInterval" => "tap_hold.typing_protection_ms",
            "superkeys.map" => "multiactions.map",
            "combos.map" => "chords.map",
            "combos.window" => "chords.window_ms",
            "combos.idleTime" => "chords.idle_ms",
            "led.brightness" => "lighting.wired.key_brightness",
            "led.brightnessUG" => "lighting.wired.underglow_brightness",
            "led.brightness.wireless" => "lighting.wireless.key_brightness",
            "led.brightnessUG.wireless" => "lighting.wireless.underglow_brightness",
            "led.fade" => continue,
            "idleleds.true_sleep" => "power.sleep_enabled",
            "idleleds.true_sleep_time" => "power.sleep_delay_s",
            "idleleds.time_limit" => "lighting.wired.idle_timeout_s",
            "idleleds.wireless" => "lighting.wireless.idle_timeout_s",
            "mouse.speed" => "mouse.speed",
            "mouse.speedDelay" => "mouse.repeat_ms",
            "mouse.accelSpeed" => "mouse.acceleration",
            "mouse.accelDelay" => "mouse.acceleration_interval_ms",
            "mouse.wheelSpeed" => "mouse.scroll_speed",
            "mouse.wheelDelay" => "mouse.scroll_repeat_ms",
            "mouse.speedLimit" => "mouse.max_speed",
            "wireless.battery.savingMode" => "power.battery_saving_mode",
            "wireless.rf.power" => "rf.transmit_power",
            "wireless.rf.channelHop" => "rf.channel_hop",
            "autoshift.enabled" => "auto_shift.enabled",
            "autoshift.timeout" => "auto_shift.hold_ms",
            "capsword.enabled" => "caps_word.enabled",
            "capsword.timeout" => "caps_word.idle_timeout_ms",
            "capsword.continuation" => {
                let mask = data.parse::<u16>().unwrap();
                for (name, bit) in [
                    ("caps_word.continue_on_digits", 1),
                    ("caps_word.continue_on_backspace", 4),
                ] {
                    assert!(seen.insert(name));
                    backup.push((name, if mask & bit != 0 { "1" } else { "0" }));
                }
                continue;
            }
            name => name,
        };
        assert!(seen.insert(name));
        assert!(data.split(' ').all(|token| token.parse::<u16>().is_ok()));
        backup.push((name, data));
    }
    let index = |name| backup.iter().position(|(cmd, _)| *cmd == name).unwrap();
    let (keys, entries) = (index("keymap.custom"), index("multiactions.map"));
    if entries > keys {
        let item = backup.remove(entries);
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
        let expected = if cold && name == "rf.channel_hop" {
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
fn pointer_bindings_drag_repeat_and_release() {
    session(|io, events, poll| {
        request(
            io,
            poll,
            &format!("keymap.custom {} {} {}\n", 0x5041, 0x5008, "0 ".repeat(798)),
        );
        request(io, poll, "mouse.speed 112\n");
        request(io, poll, "mouse.repeat_ms 4\n");
        let mut matrix = dygma_split_link::Matrix::default();
        matrix.update(dygma_protocol::Side::Left, [3, 0, 0, 0, 0]);
        events.scan(&matrix);
        poll();
        assert_eq!(io.recv(0x81).unwrap(), [2, 1, 0, 0, 0, 0]);
        events.tick(4);
        poll();
        assert_eq!(io.recv(0x81), None);
        events.tick(5);
        poll();
        assert_eq!(io.recv(0x81).unwrap(), [2, 1, 9, 0, 0, 0]);
        events.scan(&dygma_split_link::Matrix::default());
        poll();
        assert_eq!(io.recv(0x81).unwrap(), [2, 0, 0, 0, 0, 0]);
        events.tick(12);
        poll();
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn interrupted_layer_state_reply_still_resynchronises_the_final_layer() {
    session(|io, _, poll| {
        io.limit_in(0x82, 0);
        commands::post(
            io,
            QUERY,
            &config_protocol::Request::SetLayers { mask: 0b1011 },
        );
        poll();
        assert_eq!(io.recv(0x81), None);
        io.event(Event::Reset);
        poll();
        io.limit_in(0x82, 4);
        mount(io, poll);
        released(io);
        assert_eq!(incoming(io).events.last(), Some(&ConfigEvent::Layer(3)));
        assert_eq!(request(io, poll, "layer.isActive 3\n"), b"true ");
    });
}

#[test]
fn full_hid_pipe_refuses_partial_records_and_wraps_in_order() {
    session(|io, events, poll| {
        let count = 8000 / 7;
        let x = |n: usize| (n % 120) as i8;
        io.limit_in(0x81, 0);
        assert!(events.system(SystemControl::Sleep));
        poll();
        for n in 0..count {
            assert!(events.mouse(0, x(n), 0, 0, 0));
        }
        assert!(!events.mouse(0, 0, 0, 0, 0));
        assert!(events.system(SystemControl::WakeUp));
        assert!(events.system(SystemControl::Released));
        assert!(!events.system(SystemControl::Sleep));
        io.limit_in(0x81, 1);
        poll();
        assert_eq!(io.recv(0x81).unwrap(), SystemControl::Sleep.report());
        assert!(events.mouse(0, x(count), 0, 0, 0));
        for n in 0..=count {
            if n == count {
                for control in [SystemControl::WakeUp, SystemControl::Released] {
                    poll();
                    assert_eq!(io.recv(0x81).unwrap(), control.report());
                }
            }
            poll();
            assert_eq!(
                io.recv(0x81).unwrap(),
                hid_reports::mouse_report(0, x(n), 0, 0, 0)
            );
        }
        poll();
        assert_eq!(io.recv(0x81), None);
    });
}

#[cfg(feature = "radio-trial")]
#[test]
fn temporary_rf_keyboard_cannot_be_mistaken_for_the_configuration_interface() {
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([1, 2], &events, &io);
    let mut settings = keyboard_settings::Configuration::default();
    let mut usb = pin!(device.run_keyboard_only(driver, &mut settings));
    let mut poll = || drain(usb.as_mut());
    io.set_vbus(true);
    poll();
    io.event(Event::Reset);
    address_and_configure(&io, &mut poll);
    io.setup([0x80, 6, 0, 2, 0, 0, 255, 0], &[]);
    poll();
    let descriptor = io.control().unwrap().unwrap();
    assert_eq!(descriptor[4], 1);
    io.setup([0x81, 6, 0, 0x22, 0, 0, 255, 0], &[]);
    poll();
    assert_eq!(
        io.control().unwrap().unwrap(),
        &dygma_device::defy::usb::REPORT_DESCRIPTOR[..200]
    );
    assert!(events.online());
}
