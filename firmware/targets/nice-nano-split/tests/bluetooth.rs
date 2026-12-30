use keyboard_engine::{geometry::KEYS, hid::names::BLUETOOTH_PAIRING};
use keyboard_settings::Configuration;
use nice_nano_split::Matrix;
use split_radio::link::Link;
use usb_composite::{
    Events,
    bluetooth::{Connection, Input, Progress},
};

#[test]
fn each_slot_advertises_the_board_and_host_number() {
    let board = keyboards::BOARD;
    if !board.firmware.iter().any(|f| f.paired_uf2()) {
        return;
    }
    for slot in 0..5 {
        let packet = board.bluetooth_advertisement(Some(slot), true);
        assert_eq!(
            &packet.data[keyboards::Advertisement::NAME_OFFSET..packet.len],
            format!("{} {}", board.name, slot + 1).as_bytes()
        );
    }
}

#[test]
fn encrypted_host_gets_both_halves_then_releases_missing_keys() {
    match keyboards::BOARD.firmware.first().and_then(|f| f.shield) {
        Some(keyboards::Shield::Corne5) => check::<5>(),
        Some(keyboards::Shield::Corne6) => check::<6>(),
        None => {}
    }
}

fn check<const N: usize>() {
    let letter = 1 << (N - 5);
    let mut settings = Configuration::new();
    let mut events = Events::new();
    events.load_settings(&mut settings);
    let mut host = Connection::encrypted(&mut events);
    host.subscribe(Input::Keyboard, true);
    while host.service(29, |_, _| Ok::<_, ()>(())).unwrap() != Progress::Idle {}
    let mut matrix = Matrix::<N>::default();
    let mut left = Link::new(&[7; 32], [1; 16]);
    let mut right = Link::new(&[7; 32], [2; 16]);
    let poll = left.poll();
    let reply = right
        .reply(&poll, [letter, 0, 0, 0], Default::default())
        .unwrap();
    matrix.receive_remote(0, left.read(&poll, &reply).unwrap());
    for (now, outer, keys) in [
        (0, letter, &[20, 19][..]),
        (60, letter, &[20]),
        (61, 0, &[]),
    ] {
        host.events().tick(now);
        let rows = matrix.sample(now, [outer, 0, 0, 0]);
        host.events()
            .scan_rows(rows.as_slice().try_into().unwrap(), &mut || {});
        let mut expected = [0u8; 29];
        for &usage in keys {
            expected[1 + usage / 8] |= 1 << (usage % 8);
        }
        assert_eq!(
            host.service(29, |kind, bytes| {
                assert_eq!(kind, Input::Keyboard);
                assert_eq!(bytes, expected);
                Ok::<_, ()>(())
            }),
            Ok(Progress::Sent)
        );
    }
    drop(host);
    assert!(!events.online());
}

#[test]
fn legacy_bluetooth_key_selects_slot_one_once() {
    let mut events = Events::new();
    let mut map = [0; KEYS];
    map[1] = BLUETOOTH_PAIRING;
    events.keyboard.borrow_mut().configure_keymap(&map);
    let host = Connection::encrypted(&mut events);
    let events = host.events();
    let mut rows = [0; keyboard_engine::geometry::ROWS];
    rows[0] = 2;
    for press in [Some(1), None] {
        events.scan_rows(rows, &mut || {});
        assert_eq!(
            events
                .keyboard
                .borrow_mut()
                .take_bluetooth()
                .and_then(|r| r.position.map(usize::from)),
            press
        );
    }
}

#[test]
fn bluetooth_chord_selects_once_without_a_physical_press() {
    let mut keyboard = keyboard_engine::keyboard::Keyboard::default();
    let mut table = [0; 289];
    table[..10].copy_from_slice(&[1, 1, 10, 255, 255, 255, 255, 0, 1, BLUETOOTH_PAIRING]);
    keyboard.chords.configure(&table, 40, 0);
    let mut rows = [0; keyboard_engine::geometry::ROWS];
    rows[0] = (1 << 1) | (1 << 10);
    keyboard.scan_rows(rows, || {}, |_| {});
    assert!(keyboard.take_bluetooth().is_some());
    keyboard.scan_rows(rows, || {}, |_| {});
    assert!(keyboard.take_bluetooth().is_none());
    keyboard.scan_rows([0; keyboard_engine::geometry::ROWS], || {}, |_| {});
    keyboard.scan_rows(rows, || {}, |_| {});
    assert_eq!(keyboard.take_bluetooth().unwrap().position, None);
}

#[test]
fn offline_system_layer_resolves_all_five_slot_taps_and_holds() {
    if keyboards::BOARD.model != "corne-mini-36" {
        return;
    }
    for slot in 0..5 {
        for hold in [false, true] {
            let mut events = Events::new();
            events.load_settings(&mut Configuration::new());
            events.enable_bluetooth_controls();
            let events = &events;
            let mut rows = [0; keyboard_engine::geometry::ROWS];
            let scan = |now, rows| {
                events.tick(now);
                events.scan_rows(rows, &mut || {});
            };
            rows[3] = 1 << 4;
            scan(10, rows);
            rows[3] |= 1 << 7;
            scan(20, rows);
            assert_eq!(events.keyboard.borrow().top_layer(), 3);
            assert_eq!(
                events.keyboard.borrow().bluetooth_tap(25 + slot),
                Some(slot as u8)
            );
            rows[2] = 2 << slot;
            scan(40, rows);
            assert!(events.keyboard.borrow_mut().take_bluetooth().is_none());
            if hold {
                scan(250, rows);
            }
            rows[2] = 0;
            scan(if hold { 280 } else { 80 }, rows);
            let result = events.keyboard.borrow_mut().take_bluetooth().unwrap();
            assert_eq!(result.action, slot as u8 + if hold { 5 } else { 0 });
            assert!(!events.online());
        }
    }
}

#[test]
fn bluetooth_edits_persist_in_the_usb_settings_format() {
    use config_protocol::{self as protocol, Assembler, MAX_MESSAGE, Request, Response};
    use embassy_futures::block_on;
    use keyboard_settings::{MAX_RECORD, SaveState};
    use usb_composite::{Identity, Platform, bluetooth::configuration::Channel};

    struct Memory(Vec<u8>);
    impl Platform for Memory {
        fn identity(&self) -> Identity {
            usb_composite::NoPlatform.identity()
        }
        async fn save(&mut self, config: &mut Configuration) -> SaveState {
            self.0.resize(MAX_RECORD, 0);
            let n = config.model().encode_record(&mut self.0).unwrap();
            self.0.truncate(n);
            SaveState::Saved
        }
    }

    let mut settings = Configuration::new();
    settings.save_state = SaveState::Ready;
    let mut memory = Memory(vec![]);
    let mut events = Events::new();
    events.load_settings(&mut settings);
    let mut channel = Channel::paired(&events);
    for (request, response) in [
        (
            Request::WriteLayerName {
                layer: 0,
                name: "Dvorak",
            },
            Response::Done,
        ),
        (
            Request::ReadLayerName { layer: 0 },
            Response::LayerName("Dvorak"),
        ),
        (Request::Save, Response::Save(protocol::SaveState::Saved)),
    ] {
        let mut buf = [0; MAX_MESSAGE];
        let data = protocol::encode(&request, &mut buf).unwrap();
        let mut reply = None;
        for frame in protocol::bluetooth_frames(3, false, data) {
            reply = block_on(channel.receive(&frame, &mut settings, &mut memory)).unwrap();
        }
        let mut rx = Assembler::<MAX_MESSAGE>::default();
        let mut received = false;
        for frame in reply.unwrap().reports() {
            if let Some(message) = rx.push_bluetooth(&frame).unwrap() {
                assert_eq!(protocol::decode(message.bytes), Some(response));
                received = true;
            }
        }
        assert!(received);
    }
    let mut reboot = Configuration::new();
    reboot.model_mut().load_record(&memory.0).unwrap();
    assert_eq!(reboot.model().layer_name(0), Some("Dvorak"));
}

#[test]
fn corne_reports_both_voltages_and_clears_the_right_reading_on_link_loss() {
    use config_protocol::{Link as Transport, Side};
    use split_radio::battery::Battery;
    let mut matrix = Matrix::<5>::default();
    let mut left = Link::new(&[9; 32], [1; 16]);
    let mut right = Link::new(&[9; 32], [2; 16]);
    let request = left.poll();
    let reply = right
        .reply(
            &request,
            [0; 4],
            Battery {
                mv: 3650,
                usb: false,
            },
        )
        .unwrap();
    matrix.receive_remote(10, left.read(&request, &reply).unwrap());
    let local = Battery {
        mv: 4000,
        usb: true,
    };
    matrix.sample(69, [0; 4]);
    for transport in [Transport::Bluetooth, Transport::Cable] {
        let report = matrix.telemetry(local, transport);
        assert_eq!(report.millivolts(), [4000, 3650]);
        let [l, r] = Side::telemetry(report);
        assert_eq!(
            (l.level, l.status, l.link()),
            (Some(80), None, Some(transport))
        );
        assert_eq!(
            (r.level, r.status, r.link()),
            (Some(15), Some(0), Some(Transport::Radio))
        );
    }
    matrix.sample(70, [0; 4]);
    let report = matrix.telemetry(local, Transport::Bluetooth);
    assert_eq!(report.millivolts(), [4000, 0]);
    assert_eq!(report.right, Default::default());
}
