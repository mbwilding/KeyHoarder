use super::*;
use defy_half::{
    coprocessor::{Frame, MAX_FRAME, StartupState},
    dock::RelayRadio,
};
use dygma_neuron_wireless::{
    bluetooth::{Connection, Input, Progress},
    bridge::dock::{Relay, Startup, serve},
};
use dygma_protocol::rf::Receive;
use dygma_protocol::{HAS_KEYS, Packet, SLOT_SIZE};
use keyboard_engine::geometry::{COLUMNS, KEYS};

type Slot = [u8; SLOT_SIZE];

fn slot(device: u8, command: u8, payload: &[u8]) -> Slot {
    Packet {
        device,
        command,
        payload,
        more: false,
    }
    .to_spi_slot()
    .unwrap()
}

/// A real half clocks out the whole armed reply.
trait Clocked {
    fn clock(&mut self, now: u32, events: &Events, pad: &Keypad, rx: &[u8]) -> Result<(), Error>;
}

impl Clocked for Relay {
    fn clock(&mut self, now: u32, events: &Events, pad: &Keypad, rx: &[u8]) -> Result<(), Error> {
        let mut bytes = rx.to_vec();
        bytes.resize(rx.len().max(self.response().len()), 255);
        self.transfer(now, events, pad, &bytes)
    }
}

#[derive(Default)]
struct Harness {
    relay: Relay,
    pad: Keypad,
}

impl Harness {
    fn send(&mut self, events: &Events, now: u32, slots: &[Slot]) -> Result<(), Error> {
        self.relay.clock(now, events, &self.pad, &[2, 1])?;
        let mut bytes = vec![(2 + slots.len() * SLOT_SIZE) as u8, 3];
        bytes.extend_from_slice(slots.as_flattened());
        self.relay.clock(now, events, &self.pad, &bytes)
    }

    fn read(&mut self, events: &Events, now: u32) -> Option<(u8, u8)> {
        self.relay.clock(now, events, &self.pad, &[2, 2]).unwrap();
        let bytes = self.relay.response();
        if bytes.len() == 2 {
            return None;
        }
        let packet = Packet::from_spi_slot(bytes[2..].try_into().unwrap()).unwrap();
        Some((packet.device, packet.command))
    }

    fn connect(&mut self, events: &Events) {
        self.send(events, 0, &[slot(9, 1, &[]), slot(10, 1, &[])])
            .unwrap();
        assert_eq!(self.read(events, 1), Some((9, 1)));
        assert_eq!(self.read(events, 1), Some((10, 1)));
        self.send(events, 2, &[slot(10, 2, &[]), slot(9, 2, &[])])
            .unwrap();
        for cmd in [2, 51, 52] {
            for id in [9, 10] {
                assert_eq!(self.read(events, 3), Some((id, cmd)));
                if cmd == 52 {
                    let packet =
                        Packet::from_spi_slot(self.relay.response()[2..].try_into().unwrap())
                            .unwrap();
                    assert_eq!(
                        packet.payload,
                        dygma_connection::Signals {
                            ble: dygma_connection::Ble::Initialised,
                            ..dock_signals([true, false])
                        }
                        .host_status(true)
                    );
                }
            }
        }
    }
}

#[test]
fn docked_bluetooth_wakes_on_the_first_key_after_true_sleep() {
    use dygma_neuron_wireless::status_light::{LEVEL, StatusLight};

    let mut events = Events::new();
    let mut map = [0; KEYS];
    map[COLUMNS + 2] = 4;
    events.keyboard.borrow_mut().configure_keymap(&map);
    events.keyboard.borrow_mut().idle.configure(0, 60, Some(60));
    let mut h = Harness::default();
    h.connect(&events);
    assert!(h.pad.resume());
    let mut session = Connection::encrypted(&mut events);
    session.subscribe(Input::Keyboard, true);
    let mut led = StatusLight::default();
    let mut reports = Vec::new();
    let mut sleep = Vec::new();
    for now in 4..130_050 {
        let events = session.events();
        h.relay.tick(now, events, &h.pad);
        if now == 4 || now == 130_000 || now == 130_030 {
            let key = if now == 130_000 { 4 } else { 0 };
            h.send(
                events,
                now,
                &[
                    slot(9, HAS_KEYS, &[0, key, 0, 0, 0]),
                    slot(10, HAS_KEYS, &[0; 5]),
                ],
            )
            .unwrap();
        }
        if now % 10 == 0 {
            h.relay.clock(now, events, &h.pad, &[255, 255]).unwrap();
            if let Some((side, 4)) = h.read(events, now) {
                sleep.push(side);
            }
        }
        let levels = led.levels(now, h.pad.connected(), events);
        match now {
            70_000 => {
                assert!(events.display.borrow().disabled());
                assert_eq!(levels, [LEVEL, 0]);
            }
            127_500 => {
                assert!(events.keyboard.borrow().idle.sleeping());
                assert_eq!(levels, [4, 0]);
            }
            130_001 => {
                assert!(!events.keyboard.borrow().idle.sleeping());
                assert_eq!(levels, [LEVEL, 0]);
            }
            _ => (),
        }
        while session
            .service(29, |kind, data| {
                assert_eq!(kind, Input::Keyboard);
                reports.push((now, data[1]));
                Ok::<_, ()>(())
            })
            .unwrap()
            != Progress::Idle
        {}
    }
    sleep.sort_unstable();
    assert_eq!(sleep, [9, 10]);
    assert_eq!(reports, [(4, 0), (130_000, 16), (130_030, 0)]);
}

#[test]
fn one_socket_accepts_both_hands_for_pairing_and_typing() {
    let mut events = Events::new();
    let mut map = [0; KEYS];
    map[COLUMNS + 2] = 4;
    map[COLUMNS + 13] = 5;
    events.keyboard.borrow_mut().configure_keymap(&map);
    let mut h = Harness::default();
    h.connect(&events);
    h.send(
        &events,
        4,
        &[slot(9, HAS_KEYS, &[0; 5]), slot(10, HAS_KEYS, &[0; 5])],
    )
    .unwrap();
    assert!(poll_once(h.pad.wait_ready()).is_ready());
    assert!(h.pad.resume());
    let mut remote = configured_radio(Side::Left);
    join_radio(&mut remote);
    let mut session = Connection::encrypted(&mut events);
    session.subscribe(Input::Keyboard, true);
    let mut reports = Vec::new();
    for now in 100..1250 {
        let events = session.events();
        h.relay.tick(now, events, &h.pad);
        let left = if (125..275).contains(&now) { 4 } else { 0 };
        h.send(events, now, &[slot(9, HAS_KEYS, &[0, left, 0, 0, 0])])
            .unwrap();
        if now < 200 || now == 248 {
            let data = if now == 248 {
                let mut level = b"DP".to_vec();
                level.extend_from_slice(&slot(4, 40, &[64])[..5]);
                level
            } else {
                report(4, if now >= 150 { 4 } else { 0 })
            };
            radio_read(&mut remote, &data);
            assert_eq!(
                remote.forward(|packet| h.send(events, now, &[packet]).is_ok()),
                Ok(Receive::Accepted(data.len()))
            );
            if now == 248 {
                assert_eq!(h.relay.telemetry().right.level, Some(64));
            }
        }
        loop {
            let progress = session
                .service(29, |kind, data| {
                    assert_eq!(kind, Input::Keyboard);
                    reports.push((now, data[1]));
                    Ok::<_, ()>(())
                })
                .unwrap();
            if progress == Progress::Idle {
                break;
            }
        }
    }
    assert_eq!(
        reports,
        [(100, 0), (125, 16), (150, 48), (275, 32), (1248, 0)]
    );
}

#[test]
fn rejected_slot_does_not_block_the_other_hand() {
    let events = Events::new();
    let mut h = Harness::default();
    h.connect(&events);
    let mut bad = slot(10, HAS_KEYS, &[0; 5]);
    bad[3] ^= 1;
    for (fault, err) in [
        (bad, Error::InvalidCrc),
        (slot(1, HAS_KEYS, &[0; 5]), Error::UnexpectedDevice),
    ] {
        assert_eq!(h.send(&events, 4, &[fault, slot(9, 3, &[])]), Err(err));
        h.send(&events, 5, &[slot(9, 1, &[])]).unwrap();
        assert!((0..64).any(|_| h.read(&events, 6) == Some((9, 1))));
        h.send(&events, 7, &[slot(9, 2, &[])]).unwrap();
    }
}

#[test]
fn dock_routes_pairing_lights_and_expires_each_battery_independently() {
    let events = Events::new();
    let mut h = Harness::default();
    h.connect(&events);
    h.relay.tick(4, &events, &h.pad);
    let mut lights = vec![];
    for _ in 0..64 {
        let Some((id, cmd)) = h.read(&events, 4) else {
            break;
        };
        if cmd == 21 {
            lights.push(id);
        }
    }
    assert_eq!(lights, [9, 10]);
    h.send(&events, 5, &[slot(10, 40, &[68]), slot(9, 40, &[71])])
        .unwrap();
    let t = h.relay.telemetry();
    assert_eq!((t.left.level, t.right.level), (Some(71), Some(68)));
    assert_eq!(
        config_protocol::Side::telemetry(t).map(|side| side.device),
        [9, 10]
    );
    h.send(&events, 985, &[slot(9, 40, &[70])]).unwrap();
    h.relay.tick(1005, &events, &h.pad);
    let t = h.relay.telemetry();
    assert_eq!((t.left.level, t.right.level), (Some(70), None));
    h.relay.disconnect(1006, &events, &h.pad);
    assert_eq!(h.relay.telemetry(), Default::default());
    assert_eq!(h.relay.response().len(), 2);
    h.connect(&events);
}

#[test]
fn cold_dock_probes_as_bluetooth_neuron_only_on_a_read_grant() {
    let events = Events::new();
    let mut h = Harness::default();
    let start = u32::MAX - 50;
    for _ in 0..4 {
        h.relay.clock(start, &events, &h.pad, &[255, 255]).unwrap();
        assert_eq!(h.relay.response(), [2, 0x85]);
    }
    assert_eq!(h.read(&events, start), Some((8, 1)));
    assert_eq!(h.read(&events, 48), None);
    assert_eq!(h.read(&events, 49), Some((8, 1)));
    h.send(&events, 50, &[slot(9, 2, &[])]).unwrap();
    assert_eq!(h.read(&events, 51), Some((9, 2)));
    assert!(!h.relay.telemetry().right.connected);
    h.send(&events, 52, &[slot(10, 2, &[])]).unwrap();
    assert_eq!(h.read(&events, 53), Some((10, 2)));
}

#[test]
fn both_scanners_share_the_dock_during_pairing() {
    use defy_half::dock::Peer;
    let mut relay = Relay::default();
    let pad = Keypad::default();
    let mut menu = core::pin::pin!(pad.choose([true, false, false, false, false]));
    assert!(poll_once(menu.as_mut()).is_pending());
    let mut missed = None;
    let events = Events::new();
    let mut peers = [Side::Left, Side::Right].map(Peer::new);
    let mut boot = Startup::default();
    let port = (0..1000)
        .step_by(10)
        .find_map(|now| boot.sample(now, dock_signals([true, false])));
    assert_eq!(port, Some(Port::One));
    relay.clock(0, &events, &pad, &[2, 2]).unwrap();
    let probe = relay.response()[2..].try_into().unwrap();
    let mut radio = configure_from_probe(Side::Left, probe);
    peers[0].receive(probe).unwrap();
    let mut control = Vec::new();
    let mut lights = 0;
    for now in 0..1450 {
        if now == 1100 {
            assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Pair(1)));
            assert!(poll_once(pad.wait_ready()).is_ready());
        }
        if now == 600 {
            assert!(radio.online());
            peers[1] = Peer::new(Side::Right);
            let mut restart = b"DP".to_vec();
            restart.extend_from_slice(&slot(4, 1, &[])[..4]);
            radio_read(&mut radio, &restart);
            assert_eq!(radio.forward(|_| false), Ok(Receive::Blocked));
            assert_eq!(
                radio.forward(|packet| {
                    assert_eq!(packet, slot(10, 3, &[]));
                    relay.clock(now, &events, &pad, &[2, 1]).unwrap();
                    let mut tx = [0; 34];
                    tx[..2].copy_from_slice(&[34, 3]);
                    tx[2..].copy_from_slice(&packet);
                    relay.clock(now, &events, &pad, &tx).unwrap();
                    true
                }),
                Ok(Receive::Accepted(6))
            );
            assert!(!radio.online());
            assert!(relay.telemetry().left.connected);
            assert!(!relay.telemetry().right.connected);
        }
        if now == 150 {
            assert!(peers[0].half.online());
            assert!(!peers[1].half.online());
            radio_event(&mut radio, 0x4012);
        }
        if radio.handshake(now, |frame| {
            let bytes = frame.payload;
            control.push((now, bytes[2]));
            peers[1].receive_rf(bytes).unwrap();
            true
        }) {
            write_ack(&mut radio, now, 0);
        }
        relay.tick(now, &events, &pad);
        relay.clock(now, &events, &pad, &[2, 2]).unwrap();
        if relay.response().len() > 2 {
            let id = relay.response()[3];
            let slot = relay.response()[2..].try_into().unwrap();
            match id {
                8 | 9 => peers[0].receive(slot).unwrap(),
                10 => {
                    assert!(radio.online());
                    if slot[0] != 2 {
                        assert!(!radio.send_remote(now, slot, |_| false).unwrap());
                    }
                    assert!(
                        radio
                            .send_remote(now, slot, |frame| {
                                let bytes = frame.payload;
                                let (packet, tail) = Packet::from_rf(bytes).unwrap();
                                assert!(tail.is_empty());
                                if packet.command == 21 {
                                    lights += 1;
                                }
                                peers[1].receive_rf(bytes).unwrap();
                                true
                            })
                            .unwrap()
                    );
                    if slot[0] != 2 {
                        write_ack(&mut radio, now, 0);
                    }
                }
                _ => panic!("unexpected destination"),
            }
        }
        for (i, peer) in peers.iter_mut().enumerate() {
            let mut rows = [0; 5];
            if (950..1030).contains(&now) && i == 0 {
                rows[0] = 4;
            }
            if (1150..1190).contains(&now) && i == 0 {
                rows[0] = 2;
            }
            if let Some(slot) = peer.scan(now, rows) {
                if now == 1154 {
                    missed = Some(slot);
                    continue;
                }
                if let Some(previous) = missed.take() {
                    assert_eq!(slot, previous);
                    assert_eq!(now, 1155);
                }
                let slot = if i == 1 {
                    let mut packet = Packet::from_spi_slot(&slot).unwrap();
                    packet.device = 4;
                    let mut buffer = [0; dygma_protocol::MAX_RF_SIZE];
                    let bytes = packet.write_rf(&mut buffer).unwrap();
                    radio_read(&mut radio, bytes);
                    let mut output = None;
                    assert_eq!(
                        radio.forward(|packet| {
                            output = Some(packet);
                            true
                        }),
                        Ok(Receive::Accepted(bytes.len()))
                    );
                    output.unwrap()
                } else {
                    slot
                };
                relay.clock(now, &events, &pad, &[2, 1]).unwrap();
                let mut tx = [0; 34];
                tx[..2].copy_from_slice(&[34, 3]);
                tx[2..].copy_from_slice(&slot);
                relay.clock(now, &events, &pad, &tx).unwrap();
                peer.accepted(now);
            }
            if now == 1140 {
                assert_eq!(
                    peer.half
                        .lights()
                        .strip_buffer(255)
                        .iter()
                        .filter(|&&v| v != 0)
                        .count(),
                    2
                );
            }
        }
    }
    assert_eq!(control, [(150, 1), (151, 2), (600, 1), (601, 2)]);
    assert!(lights > 0);
    assert!(missed.is_none());
    assert!(peers.iter().all(|p| p.half.online()));
    assert!(!pad.connected());
    assert!(pad.resume());
}

#[test]
fn held_keys_refresh_and_release_repeats_once() {
    let mut peer = defy_half::dock::Peer::new(Side::Right);
    peer.receive(&slot(8, 1, &[])).unwrap();
    assert_eq!(peer.scan(0, [0; 5]), Some(slot(10, 2, &[])));
    peer.accepted(0);
    peer.receive(&slot(10, 2, &[])).unwrap();
    let mut states = Vec::new();
    for now in 1..=175 {
        let mut rows = [0; 5];
        if (10..100).contains(&now) {
            rows[1] = 4;
        }
        if let Some(bytes) = peer.scan(now, rows) {
            let packet = Packet::from_spi_slot(&bytes).unwrap();
            if packet.command == HAS_KEYS {
                states.push((now, packet.payload[1]));
            }
            peer.accepted(now);
        }
    }
    assert_eq!(
        states,
        [
            (1, 0),
            (14, 4),
            (30, 4),
            (46, 4),
            (62, 4),
            (78, 4),
            (94, 4),
            (104, 0),
            (107, 0)
        ]
    );
}

fn configured_radio(local: Side) -> RelayRadio {
    let events = Events::new();
    let mut h = Harness::default();
    assert_eq!(h.read(&events, 0), Some((8, 1)));
    configure_from_probe(local, h.relay.response()[2..].try_into().unwrap())
}

fn configure_from_probe(local: Side, probe: &Slot) -> RelayRadio {
    let address = dygma_protocol::rf::Address::new(0x12345678).unwrap();
    let (remote, last) = match local {
        Side::Left => (Side::Right, "44531500090002803b"),
        Side::Right => (Side::Left, "44531500090001e30b"),
    };
    for id in [5, 7, 9, 10] {
        assert!(matches!(
            RelayRadio::from_probe(local, address, &slot(id, 1, &[]), 0, 0, 200),
            Err(Error::UnexpectedDevice)
        ));
    }
    let mut setup = RelayRadio::from_probe(local, address, probe, 0, 1, 200).unwrap();
    assert_eq!(setup.advance(0, |_| panic!()), StartupState::WaitMs(1));
    for (expected, command, payload) in [
        ("4453010008004c68", 0x8001, &[1][..]),
        ("44530400080009d4", 0x8004, &[0; 6]),
        ("445305000800bda2", 0x8005, &[0; 8]),
        ("4453130009000166c6", 0x8002, &[0; 2]),
        ("445317020900082133", 0x8002, &[0; 2]),
        ("445319020c00785634120b21", 0x8002, &[0; 2]),
        ("445311000800eb73", 0x8002, &[0; 2]),
        (last, 0x8002, &[0; 2]),
    ] {
        assert_eq!(setup.configured_pipe(), None);
        assert_eq!(setup.advance(1, |_| false), StartupState::Blocked);
        assert_eq!(
            setup.advance(1, |frame| {
                let mut buf = [0; MAX_FRAME];
                let wire = frame.encode(&mut buf).unwrap();
                assert_eq!(
                    wire.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                    expected
                );
                true
            }),
            StartupState::WaitMs(200)
        );
        if command == 0x8002 {
            setup
                .accept(
                    1,
                    Frame {
                        command,
                        payload: &[2, 0],
                    },
                )
                .unwrap();
            assert_eq!(setup.advance(1, |_| panic!()), StartupState::WaitMs(200));
        }
        setup.accept(1, Frame { command, payload }).unwrap();
    }
    assert_eq!(setup.advance(2, |_| panic!()), StartupState::Ready);
    assert_eq!(setup.configured_pipe(), Some(remote));
    setup
}

#[test]
fn first_dock_probe_selects_the_stock_host_role_and_opposite_pipe() {
    for local in [Side::Left, Side::Right] {
        let mut setup = configured_radio(local);
        let remote = setup.configured_pipe().unwrap();
        let pipe = if remote == Side::Left { 1 } else { 2 };
        let event = |command| Frame {
            command,
            payload: if pipe == 1 { &[1] } else { &[2] },
        };
        assert_eq!(
            setup.accept(103, event(0x4011)),
            Err(Error::UnexpectedCommand)
        );
        assert_eq!(
            setup.accept(
                103,
                Frame {
                    command: 0x4012,
                    payload: &[3 - pipe]
                }
            ),
            Err(Error::UnexpectedDevice)
        );
        setup.accept(104, event(0x4012)).unwrap();
        assert!(!setup.request_read(106, |_| panic!()));
        setup.accept(105, event(0x4011)).unwrap();
        assert!(!setup.request_read(106, |_| false));
        setup.accept(106, event(0x4012)).unwrap();
        let expected = if remote == Side::Left {
            [0x44, 0x53, 0x1f, 0, 8, 0, 0xb1, 0xd1]
        } else {
            [0x44, 0x53, 0x11, 2, 8, 0, 0x8b, 0x1d]
        };
        assert!(
            setup.request_read(106, |request| request.encode(&mut [0; MAX_FRAME]).unwrap()
                == expected)
        );
        assert!(!setup.request_read(106, |_| panic!()));
        setup.accept(107, event(0x4011)).unwrap();
        setup.accept(108, event(0x4013)).unwrap();
        assert!(!setup.request_read(106, |_| panic!()));
        setup.accept(109, event(0x4012)).unwrap();
        setup.accept(110, event(0x4011)).unwrap();
        setup
            .accept(
                111,
                Frame {
                    command: 0x4001,
                    payload: &[],
                },
            )
            .unwrap();
        assert_eq!(setup.configured_pipe(), None);
        assert!(!setup.request_read(106, |_| panic!()));
    }
}

fn write_ack(radio: &mut RelayRadio, now: u32, status: u16) {
    radio
        .accept(
            now,
            Frame {
                command: 0x8002,
                payload: &status.to_le_bytes(),
            },
        )
        .unwrap();
}

fn join_radio(radio: &mut RelayRadio) {
    radio_event(radio, 0x4012);
    let side = radio.configured_pipe().unwrap();
    let id = dygma_protocol::rf::side_device(side);
    assert!(radio.handshake(110, |data| data.payload == [68, 80, 1, 6, 0, 0x6b]));
    write_ack(radio, 110, 0);
    let mut data = b"DP".to_vec();
    data.extend_from_slice(&slot(id, 2, &[])[..4]);
    radio_read(radio, &data);
    assert_eq!(
        radio.forward(|packet| packet == slot(id + 6, 2, &[])),
        Ok(Receive::Accepted(6))
    );
    assert!(radio.handshake(111, |data| data.payload == [68, 80, 2, 6, 0, 0x51]));
    write_ack(radio, 111, 0);
    assert!(radio.online());
}

fn radio_event(radio: &mut RelayRadio, command: u16) {
    let pipe = if radio.configured_pipe() == Some(Side::Left) {
        1
    } else {
        2
    };
    radio
        .accept(
            110,
            Frame {
                command,
                payload: &[pipe],
            },
        )
        .unwrap();
}

fn radio_read(radio: &mut RelayRadio, payload: &[u8]) {
    radio_event(radio, 0x4011);
    let mut command = 0;
    assert!(radio.request_read(110, |frame| {
        command = frame.command | 0x8000;
        true
    }));
    let mut buf = [0; MAX_FRAME];
    let bytes = Frame { command, payload }.encode(&mut buf).unwrap();
    let (reply, tail) = Frame::parse(bytes).unwrap();
    assert!(tail.is_empty());
    radio.accept(110, reply).unwrap();
}

fn report(device: u8, key: u8) -> Vec<u8> {
    let mut bytes = b"DP".to_vec();
    bytes.extend_from_slice(&slot(device, HAS_KEYS, &[0, key, 0, 0, 0])[..9]);
    bytes
}

#[test]
fn remote_rf_edges_reach_bluetooth_once_even_when_split_or_blocked() {
    for (local, id, bit) in [(Side::Left, 4, 32), (Side::Right, 3, 16)] {
        let mut radio = configured_radio(local);
        join_radio(&mut radio);
        let mut events = Events::new();
        let mut map = [0; KEYS];
        map[COLUMNS + 2] = 4;
        map[COLUMNS + 13] = 5;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let mut h = Harness::default();
        h.connect(&events);
        assert!(h.pad.resume());
        let mut session = Connection::encrypted(&mut events);
        session.subscribe(Input::Keyboard, true);
        let mut reports = Vec::new();
        let mut expected = vec![0];
        for now in 4..400 {
            let events = session.events();
            if now == 4 {
                h.send(
                    events,
                    now,
                    &[slot(9, HAS_KEYS, &[0; 5]), slot(10, HAS_KEYS, &[0; 5])],
                )
                .unwrap();
            }
            h.relay.tick(now, events, &h.pad);
            if now >= 120 && (now - 120) % 24 == 0 {
                let split = ((now - 120) / 24) as usize;
                let data = [report(id, 4), report(id, 0)].concat();
                radio_read(&mut radio, &data[..split]);
                assert_eq!(
                    radio.forward(|_| false),
                    Ok(if split == 11 {
                        Receive::Blocked
                    } else {
                        Receive::Incomplete
                    })
                );
                radio_read(&mut radio, &data[split..]);
                expected.extend([bit, 0]);
            }
            if now >= 120 && (now - 120) % 12 == 0 {
                let key = if (now - 120) % 24 == 0 { 4 } else { 0 };
                assert_eq!(radio.forward(|_| false), Ok(Receive::Blocked));
                assert_eq!(
                    radio.forward(|packet| {
                        assert_eq!(packet, slot(id + 6, HAS_KEYS, &[0, key, 0, 0, 0]));
                        h.send(events, now, &[packet]).unwrap();
                        true
                    }),
                    Ok(Receive::Accepted(11))
                );
            }
            while session
                .service(29, |kind, data| {
                    assert_eq!(kind, Input::Keyboard);
                    reports.push(data[1]);
                    Ok::<_, ()>(())
                })
                .unwrap()
                != Progress::Idle
            {}
        }
        assert_eq!(reports, expected);
    }
}

#[test]
fn dock_retains_backlog_and_clears_partial_reports_on_disconnect() {
    let mut radio = configured_radio(Side::Left);
    join_radio(&mut radio);
    let press = report(4, 4);
    let release = report(4, 0);
    let bytes = [press.clone(), release.clone()].concat().repeat(5);
    radio_read(&mut radio, &bytes[..64]);
    radio_event(&mut radio, 0x4011);
    assert!(!radio.request_read(110, |_| panic!()));
    for i in 0..10 {
        if i == 5 {
            radio_read(&mut radio, &bytes[64..]);
        }
        assert_eq!(
            radio.forward(|packet| packet
                == slot(10, HAS_KEYS, &[0, if i % 2 == 0 { 4 } else { 0 }, 0, 0, 0])),
            Ok(Receive::Accepted(11))
        );
    }
    radio_read(&mut radio, &press[..9]);
    radio_event(&mut radio, 0x4013);
    assert_eq!(
        radio.forward(|p| p == slot(10, 3, &[])),
        Ok(Receive::Accepted(0))
    );
    join_radio(&mut radio);
    radio_read(&mut radio, &report(3, 4));
    assert_eq!(radio.forward(|_| panic!()), Err(Error::UnexpectedDevice));
    let mut bad = press.clone();
    bad[5] ^= 1;
    radio_read(&mut radio, &[bad, release].concat());
    assert_eq!(
        radio.forward(|_| panic!()),
        Ok(Receive::Discard(Error::InvalidCrc))
    );
    for _ in 1..11 {
        assert!(matches!(
            radio.forward(|_| panic!()),
            Ok(Receive::Discard(_))
        ));
    }
    assert_eq!(
        radio.forward(|packet| packet == slot(10, HAS_KEYS, &[0; 5])),
        Ok(Receive::Accepted(11))
    );
}

#[test]
fn pending_radio_read_is_bound_to_its_pipe_and_cancelled_by_restart() {
    let mut radio = configured_radio(Side::Left);
    join_radio(&mut radio);
    radio_event(&mut radio, 0x4011);
    assert!(radio.request_read(110, |_| true));
    radio_event(&mut radio, 0x4011);
    assert!(!radio.request_read(110, |_| panic!()));
    let data = report(4, 4);
    assert_eq!(
        radio.accept(
            110,
            Frame {
                command: 0x801f,
                payload: &data
            }
        ),
        Err(Error::UnexpectedDevice)
    );
    radio
        .accept(
            110,
            Frame {
                command: 0x8211,
                payload: &data,
            },
        )
        .unwrap();
    assert!(radio.request_read(110, |_| true));
    radio
        .accept(
            111,
            Frame {
                command: 0x4001,
                payload: &[],
            },
        )
        .unwrap();
    assert_eq!(
        radio.forward(|p| p == slot(10, 3, &[])),
        Ok(Receive::Accepted(0))
    );
    assert_eq!(radio.forward(|_| panic!()), Ok(Receive::Incomplete));
    assert_eq!(
        radio.accept(
            112,
            Frame {
                command: 0x8211,
                payload: &data
            }
        ),
        Err(Error::UnexpectedCommand)
    );
}

#[test]
fn only_broadcast_and_remote_lighting_reach_the_other_pipe() {
    let payload = core::array::from_fn::<_, 24, _>(|i| i as u8);
    for (local, remote) in [(Side::Left, 10), (Side::Right, 9)] {
        let mut radio = configured_radio(local);
        for target in [remote, 8] {
            let command = slot(target, 21, &payload);
            assert!(!radio.send_remote(110, &command, |_| panic!()).unwrap());
            join_radio(&mut radio);
            assert_eq!(
                radio.send_remote(110, &slot(19 - remote, 21, &payload), |_| panic!()),
                Err(Error::UnexpectedDevice)
            );
            assert!(
                radio
                    .send_remote(110, &command, |frame| {
                        let bytes = frame.payload;
                        assert_eq!(&bytes[..6], &[0x44, 0x50, 21, 6, 24, 0x45]);
                        assert_eq!(&bytes[6..], &payload);
                        true
                    })
                    .unwrap()
            );
            write_ack(&mut radio, 110, 0);
            radio_event(&mut radio, 0x4013);
            assert_eq!(
                radio.forward(|p| p == slot(remote, 3, &[])),
                Ok(Receive::Accepted(0))
            );
        }
    }
}

#[test]
fn dock_waits_for_radio_ack_and_retries_only_unanswered_probes() {
    let mut radio = configured_radio(Side::Left);
    radio_event(&mut radio, 0x4012);
    let start = u32::MAX - 50;
    assert!(!radio.handshake(start, |_| false));
    assert!(radio.handshake(start, |f| f.command == 0x18 && f.payload[2] == 1));
    write_ack(&mut radio, start + 10, 2);
    assert_eq!(radio.wake_in_ms(30), Some(119));
    assert_eq!(radio.advance(30, |_| panic!()), StartupState::WaitMs(119));
    assert!(!radio.handshake(30, |_| panic!()));
    write_ack(&mut radio, 31, 0);
    assert_eq!(radio.wake_in_ms(130), Some(1));
    assert!(!radio.handshake(130, |_| panic!()));
    assert_eq!(radio.wake_in_ms(131), Some(0));
    assert!(radio.handshake(131, |f| f.payload[2] == 1));
    write_ack(&mut radio, 131, 0);
    let mut hello = b"DP".to_vec();
    hello.extend_from_slice(&slot(4, 2, b"DFK4")[..8]);
    radio_read(&mut radio, &hello);
    assert_eq!(radio.forward(|_| false), Ok(Receive::Blocked));
    assert_eq!(
        radio.forward(|packet| packet == slot(10, 2, &[])),
        Ok(Receive::Accepted(10))
    );
    assert!(!radio.online());
    assert!(radio.handshake(132, |f| f.payload == [68, 80, 2, 6, 0, 0x51]));
    write_ack(&mut radio, 133, 2);
    assert!(!radio.online());
    assert!(
        !radio
            .send_remote(134, &slot(10, 21, &[1; 24]), |_| panic!())
            .unwrap()
    );
    write_ack(&mut radio, 135, 0);
    assert!(radio.online());
    assert!(
        radio
            .send_remote(136, &slot(10, 21, &[1; 24]), |f| f.command == 0x18)
            .unwrap()
    );
    assert!(
        !radio
            .send_remote(137, &slot(10, 21, &[1; 24]), |_| panic!())
            .unwrap()
    );
    write_ack(&mut radio, 138, 0);
    assert!(radio.online());
}

#[test]
fn uncertain_writes_cannot_confirm_a_new_remote() {
    for reject in [true, false] {
        let mut radio = configured_radio(Side::Right);
        radio_event(&mut radio, 0x4012);
        assert!(radio.handshake(110, |f| f.command == 0x17));
        write_ack(&mut radio, 309, 2);
        let expected = if reject {
            write_ack(&mut radio, 309, 0x104);
            StartupState::Rejected(0x104)
        } else {
            StartupState::TimedOut
        };
        assert_eq!(radio.advance(310, |_| panic!()), expected);
        assert_eq!(radio.configured_pipe(), None);
        assert!(!radio.handshake(311, |_| panic!()));
        assert_eq!(
            radio.accept(
                312,
                Frame {
                    command: 0x8002,
                    payload: &[0, 0]
                }
            ),
            Err(Error::UnexpectedCommand)
        );
    }
    let mut radio = configured_radio(Side::Left);
    radio_event(&mut radio, 0x4012);
    assert!(radio.handshake(110, |_| true));
    radio_event(&mut radio, 0x4013);
    radio_event(&mut radio, 0x4012);
    assert!(!radio.handshake(111, |_| panic!()));
    assert_eq!(
        radio.accept(
            112,
            Frame {
                command: 0x8211,
                payload: &[]
            }
        ),
        Err(Error::UnexpectedCommand)
    );
    assert!(!radio.handshake(112, |_| panic!()));
    write_ack(&mut radio, 112, 0);
    assert!(radio.handshake(113, |f| f.payload[2] == 1));
    assert!(!radio.online());
}

#[test]
fn a_refused_write_is_sent_again_without_restarting_the_radio() {
    let mut radio = configured_radio(Side::Left);
    radio_event(&mut radio, 0x4012);
    let send = |scanner: &mut RelayRadio, now, op: fn(&Frame<'_>) -> bool| {
        scanner.resend(now, |f| f.command == 0x18 && op(&f))
    };
    assert!(radio.handshake(110, |_| true));
    write_ack(&mut radio, 111, 0x107);
    assert!(radio.configured_pipe().is_some());
    assert!(!radio.handshake(112, |_| panic!()));
    assert!(!send(&mut radio, 130, |_| panic!()));
    assert!(!send(&mut radio, 131, |_| false));
    assert!(send(&mut radio, 131, |f| f.payload[2] == 1));
    write_ack(&mut radio, 132, 0);

    let mut radio = configured_radio(Side::Left);
    join_radio(&mut radio);
    let command = slot(10, 21, &[7; 24]);
    assert!(radio.send_remote(200, &command, |_| true).unwrap());
    let mut now = 200;
    for _ in 0..10 {
        write_ack(&mut radio, now, 0x107);
        assert!(radio.online());
        assert_eq!(radio.wake_in_ms(now), Some(20));
        assert!(!radio.send_remote(now, &command, |_| panic!()).unwrap());
        // Keys from the other half still get through.
        radio_event(&mut radio, 0x4011);
        assert!(radio.request_read(now, |_| true));
        radio
            .accept(
                now,
                Frame {
                    command: 0x8211,
                    payload: &[],
                },
            )
            .unwrap();
        now += 20;
        assert!(send(&mut radio, now, |f| f.payload[2] == 21
            && f.payload[6..] == [7; 24]));
    }
    write_ack(&mut radio, now, 0x107);
    assert!(!radio.online());
    assert!(radio.configured_pipe().is_some());
    assert!(!send(&mut radio, now + 20, |_| panic!()));
    assert_eq!(
        radio.forward(|p| p == slot(10, 3, &[])),
        Ok(Receive::Accepted(0))
    );
    assert!(radio.handshake(now + 20, |f| f.payload[2] == 1));

    let mut radio = configured_radio(Side::Left);
    join_radio(&mut radio);
    assert!(radio.send_remote(200, &command, |_| true).unwrap());
    write_ack(&mut radio, 201, 0x107);
    radio_event(&mut radio, 0x4013);
    radio_event(&mut radio, 0x4012);
    assert!(!send(&mut radio, 300, |_| panic!()));
}

fn dock_signals(connectors: [bool; 2]) -> dygma_connection::Signals {
    dygma_connection::Signals {
        wireless_board: true,
        vbus: Some(false),
        connectors,
        ..Default::default()
    }
}

#[test]
fn dock_needs_a_stable_socket_without_usb_power() {
    for vbus in [None, Some(true), Some(false)] {
        for connectors in [[false, false], [false, true], [true, true], [true, false]] {
            let mut boot = Startup::default();
            let mut signals = dock_signals(connectors);
            signals.vbus = vbus;
            let start = u32::MAX - 700;
            for t in (0..=500).step_by(10) {
                assert_eq!(boot.sample(start + t, dock_signals([true, false])), None);
            }
            if signals.connectors == [true, false] && vbus == Some(false) {
                continue;
            }
            assert_eq!(boot.sample(start + 510, signals), None);
            let port = (520..1400u32).step_by(10).find_map(|t| {
                let port = boot.sample(start.wrapping_add(t), dock_signals([false, true]));
                if t <= 1010 {
                    assert_eq!(port, None);
                }
                port
            });
            assert_eq!(port, Some(Port::Two));
        }
    }
}

struct Stalled<'a>(&'a core::cell::Cell<usize>);

impl dygma_neuron_wireless::bridge::Socket for Stalled<'_> {
    fn prepare(&mut self, plan: Option<(dygma_protocol::spi::Rearm, u32, u32)>) {
        let (plan, _, limit) = plan.unwrap();
        assert_eq!(limit, 25);
        assert_eq!(plan.reply(&[2, 1], false), Some([2, 0x80]));
        assert_eq!(plan.reply(&[2, 2], false), None);
    }

    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        self.0.set(self.0.get() + 1);
        if self.0.get() == 1 {
            rx[..2].copy_from_slice(&[2, 2]);
            return Some(2);
        }
        assert_eq!(&tx[2..], &slot(8, 1, &[]));
        core::future::pending().await
    }
}

#[test]
fn usb_return_stops_the_menu_or_pairing_even_with_stalled_spi() {
    use core::cell::Cell;
    for pairing in [false, true] {
        let events = Events::new();
        let mut h = Harness::default();
        if pairing {
            h.connect(&events);
        }
        let mut choice = core::pin::pin!(h.pad.choose([false; 5]));
        if !pairing {
            assert!(poll_once(choice.as_mut()).is_pending());
        }
        let count = Cell::new(0);
        let now = Cell::new(4);
        let mut worker = core::pin::pin!(serve(
            Stalled(&count),
            &events,
            &h.pad,
            || now.get(),
            |_| Some(now.get() == 20)
        ));
        for t in 4..20 {
            now.set(t);
            assert!(poll_once(worker.as_mut()).is_pending());
        }
        now.set(20);
        assert!(poll_once(worker.as_mut()).is_ready());
        assert_eq!(count.get(), 2);
        if pairing {
            assert!(poll_once(h.pad.wait_for_cancel()).is_ready());
        }
        assert_eq!(poll_once(choice.as_mut()), Poll::Ready(Choice::Exit));
    }
}

#[test]
fn pipe_loss_releases_only_the_remote_hand_before_rejoin() {
    for (local, id, retained) in [(Side::Left, 4, 16), (Side::Right, 3, 32)] {
        let mut radio = configured_radio(local);
        join_radio(&mut radio);
        let mut events = Events::new();
        let mut map = [0; KEYS];
        map[COLUMNS + 2] = 4;
        map[COLUMNS + 13] = 5;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let mut h = Harness::default();
        h.connect(&events);
        assert!(h.pad.resume());
        let mut session = Connection::encrypted(&mut events);
        session.subscribe(Input::Keyboard, true);
        let mut reports = Vec::new();
        for now in 100..140 {
            let events = session.events();
            h.relay.tick(now, events, &h.pad);
            match now {
                100 | 120 => {
                    let key = if now == 100 { 0 } else { 4 };
                    h.send(
                        events,
                        now,
                        &[
                            slot(9, HAS_KEYS, &[0, key, 0, 0, 0]),
                            slot(10, HAS_KEYS, &[0, key, 0, 0, 0]),
                        ],
                    )
                    .unwrap();
                }
                121 => {
                    radio_event(&mut radio, 0x4013);
                    radio_event(&mut radio, 0x4013);
                    assert_eq!(radio.forward(|_| false), Ok(Receive::Blocked));
                    radio_event(&mut radio, 0x4012);
                    assert_eq!(radio.wake_in_ms(now), None);
                    assert!(!radio.handshake(now, |_| panic!()));
                }
                122 => {
                    assert_eq!(
                        radio.forward(|packet| {
                            assert_eq!(packet, slot(id + 6, 3, &[]));
                            h.send(events, now, &[packet]).unwrap();
                            true
                        }),
                        Ok(Receive::Accepted(0))
                    );
                    assert_eq!(radio.forward(|_| panic!()), Ok(Receive::Incomplete));
                    assert_eq!(radio.wake_in_ms(now), Some(0));
                    assert!(radio.handshake(now, |_| true));
                }
                _ => {}
            }
            while session
                .service(29, |kind, data| {
                    assert_eq!(kind, Input::Keyboard);
                    reports.push((now, data[1]));
                    Ok::<_, ()>(())
                })
                .unwrap()
                != Progress::Idle
            {}
        }
        assert_eq!(reports, [(100, 0), (120, 16), (120, 48), (122, retained)]);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CableFault {
    Grant,
    Lost,
    Corrupt,
    Confirmation,
}

fn exchange_cable(
    cable: &mut defy_half::dock::Cable,
    h: &mut Harness,
    events: &Events,
    now: u32,
    fault: Option<CableFault>,
) -> bool {
    let lose = fault.map(|fault| match fault {
        CableFault::Grant => 1,
        CableFault::Lost => 2,
        CableFault::Corrupt | CableFault::Confirmation => 3,
    });
    for step in 0..8 {
        let mut tx = Vec::new();
        assert!(
            !cable
                .advance(|data| {
                    tx.extend_from_slice(data);
                    Ok(false)
                })
                .unwrap()
        );
        if step == 0 && lose.is_some() {
            assert_eq!(tx, [2, 1]);
        }
        let result = cable.advance(|data| {
            assert_eq!(data, tx);
            let reply = h.relay.response().to_vec();
            if fault == Some(CableFault::Corrupt) && step == 2 {
                assert_eq!(data[2], HAS_KEYS);
                data[5] ^= 1;
                assert_eq!(
                    h.relay.clock(now, events, &h.pad, data),
                    Err(Error::InvalidCrc)
                );
            } else if fault == Some(CableFault::Lost) && step == 2 {
                assert_eq!(data[2], HAS_KEYS);
            } else {
                h.relay.clock(now, events, &h.pad, data)?;
            }
            data.fill(255);
            if lose != Some(step) || fault == Some(CableFault::Corrupt) {
                data[..reply.len()].copy_from_slice(&reply);
            }
            Ok(true)
        });
        if lose == Some(step) {
            assert_eq!(result, Err(dygma_protocol::Error::UnexpectedCommand));
            cable.interrupted();
            return true;
        }
        if result.unwrap() {
            return false;
        }
    }
    panic!("unbounded dock transfer")
}

#[test]
fn scheduled_dock_delivers_both_hands_through_delayed_radio_and_cable() {
    scheduled_dock(None);
    for fault in [
        CableFault::Lost,
        CableFault::Corrupt,
        CableFault::Confirmation,
    ] {
        for at in [267, 332, 374, 437, 504, 511] {
            scheduled_dock(Some((at, fault)));
        }
    }
}

fn scheduled_dock(drop_at: Option<(u32, CableFault)>) {
    for left in [4, 0xe0, hid_reports::names::MOMENTARY_LAYER + 1] {
        scheduled_shortcut(drop_at, left, false);
    }
}

#[test]
fn custom_scanners_show_saved_slot_selection_then_type_across_the_dock() {
    for left in [4, 0xe0, hid_reports::names::MOMENTARY_LAYER + 1] {
        scheduled_shortcut(None, left, true);
    }
}

fn scheduled_shortcut(drop_at: Option<(u32, CableFault)>, left: u16, select_slot: bool) {
    use defy_half::dock::{Peer, Scanner};
    use dygma_protocol::{MAX_RF_SIZE, rf::Address};
    for (local, other, pipe) in [(Side::Left, Side::Right, 2), (Side::Right, Side::Left, 1)] {
        let mut events = Events::new();
        let mut map = [0; KEYS];
        map[COLUMNS + 2] = left;
        map[COLUMNS + 13] = 5;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let mut h = Harness::default();
        if select_slot {
            h.pad = Keypad::docked();
            assert!(poll_once(h.pad.choose([true, false, false, false, false])).is_pending());
        } else {
            assert!(h.pad.resume());
        }
        let mut local_light = None;
        let mut cable = defy_half::dock::Cable::default();
        exchange_cable(&mut cable, &mut h, &events, 0, None);
        let mut scanner = None;
        cable
            .receive(|probe| {
                scanner = Some(Scanner::from_probe(
                    local,
                    Address::new(0x12345678).unwrap(),
                    probe,
                    0,
                    1,
                    200,
                )?);
                Ok(true)
            })
            .unwrap();
        let mut scanner = scanner.unwrap();
        let mut remote = Peer::new(other);
        let mut session = Connection::encrypted(&mut events);
        session.subscribe(Input::Keyboard, true);
        let mut reports = Vec::new();
        let mut layers = Vec::new();
        let mut pending = None;
        let mut inbox = None;

        let mut blocked = 0;
        let mut faults = 0;
        for now in 1..if drop_at.is_none() { 1250 } else { 600 } {
            let overlap = (600..950).contains(&now) || (1100..1150).contains(&now);
            let events = session.events();
            h.relay.tick(now, events, &h.pad);
            if let Some((when, command, ref payload)) = pending
                && now == when
            {
                scanner
                    .accept_radio(
                        now,
                        Frame {
                            command,
                            payload: Vec::as_slice(payload),
                        },
                    )
                    .unwrap();
                pending = None;
            }
            if now == 50 {
                scanner
                    .accept_radio(
                        now,
                        Frame {
                            command: 0x4012,
                            payload: &[pipe],
                        },
                    )
                    .unwrap();
            }
            if select_slot {
                // The key for slot one is second from the outer edge.
                let key = |side| if side == Side::Left { 1 } else { 5 };
                if let Some(lights) = scanner.repaint() {
                    local_light = Some((lights.rgbw(key(local)), lights.layer()));
                }
                if matches!(now, 150 | 200 | 245) {
                    let other_light = remote.half.lights();
                    for (colour, layer) in [
                        local_light.unwrap(),
                        (other_light.rgbw(key(other)), other_light.layer()),
                    ] {
                        match now {
                            150 => assert!(
                                colour[3] > 0 && colour[..3] == [0; 3],
                                "{local:?} {now} {colour:?}"
                            ),
                            200 => assert!(
                                colour[2] > 0 && colour[..2] == [0; 2] && colour[3] == 0,
                                "{local:?} {now} {colour:?}"
                            ),
                            _ => assert_eq!(layer, Some(0)),
                        }
                    }
                }
                if now == 200 {
                    assert!(poll_once(h.pad.wait_ready()).is_ready());
                    assert!(h.pad.resume());
                }
            }
            let rows = |side, on| {
                let slot = select_slot && side == Side::Left && (155..175).contains(&now);
                [if slot { 2 } else { 0 }, if on { 4 } else { 0 }, 0, 0, 0]
            };
            if inbox.is_none()
                && let Some(packet) =
                    remote.scan(now, rows(other, (310..430).contains(&now) || overlap))
            {
                let mut packet = Packet::from_spi_slot(&packet).unwrap();
                packet.device = pipe + 2;
                inbox = Some(packet.write_rf(&mut [0; MAX_RF_SIZE]).unwrap().to_vec());
                remote.accepted(now);
                scanner
                    .accept_radio(
                        now,
                        Frame {
                            command: 0x4011,
                            payload: &[pipe],
                        },
                    )
                    .unwrap();
            }
            let mut enqueue = |frame: Frame| {
                if pending.is_some() {
                    return false;
                }
                let (command, data) = match frame.command {
                    1 => (0x8001, vec![1]),
                    4 => (0x8004, vec![0; 6]),
                    5 => (0x8005, vec![0; 8]),
                    0x13 | 0x217 | 0x219 | 0x11 | 0x15 => (0x8002, vec![0; 2]),
                    0x17 | 0x18 => {
                        remote.receive_rf(frame.payload).unwrap();
                        (0x8002, vec![0; 2])
                    }
                    0x1f | 0x211 => (frame.command | 0x8000, inbox.take().unwrap()),
                    _ => panic!(),
                };
                pending = Some((now + 3, command, data));
                true
            };
            assert!(!matches!(
                scanner.service_radio(now, &mut enqueue),
                StartupState::TimedOut | StartupState::Rejected(_)
            ));
            cable
                .receive(|packet| scanner.receive_cable(now, packet, &mut enqueue))
                .unwrap();
            scanner
                .service_cable(
                    now,
                    rows(
                        local,
                        (250..370).contains(&now)
                            || (500..507).contains(&now)
                            || (517..524).contains(&now)
                            || overlap,
                    ),
                    |packet| cable.offer(packet),
                )
                .unwrap();
            if (250..265).contains(&now) || (310..330).contains(&now) || (650..750).contains(&now) {
                blocked += 1;
            } else {
                let lose = match now {
                    265 => Some(CableFault::Grant),
                    _ if drop_at.is_some_and(|(at, _)| at == now) => {
                        drop_at.map(|(_, fault)| fault)
                    }
                    374 => Some(CableFault::Confirmation),
                    _ => None,
                };
                faults += usize::from(exchange_cable(&mut cable, &mut h, events, now, lose));
            }
            let layer = events.keyboard.borrow().top_layer();
            if layers.last().is_none_or(|&(_, previous)| previous != layer) {
                layers.push((now, layer));
            }
            while session
                .service(29, |kind, data| {
                    assert_eq!(kind, Input::Keyboard);
                    reports.push((now, [data[0], data[1]]));
                    Ok::<_, ()>(())
                })
                .unwrap()
                != Progress::Idle
            {}
        }
        assert_eq!(
            faults,
            if matches!(drop_at, None | Some((374, _))) {
                2
            } else {
                3
            }
        );
        assert!(blocked > 0);
        let (first_press, second_press) = match (select_slot, local) {
            (true, Side::Left) => (266, 332),
            (true, Side::Right) => (267, 331),
            _ => (267, 332),
        };
        if left == hid_reports::names::MOMENTARY_LAYER + 1 {
            let expected: &[(u32, u8)] = if local == Side::Left {
                &[
                    (1, 0),
                    (first_press, 1),
                    (374, 0),
                    (504, 1),
                    (511, 0),
                    (521, 1),
                    (528, 0),
                ]
            } else {
                &[(1, 0), (second_press, 1), (437, 0)]
            };
            if drop_at.is_none() {
                let after = if local == Side::Left {
                    [(604, 1), (954, 0), (1104, 1), (1154, 0)]
                } else {
                    [(607, 1), (957, 0), (1107, 1), (1158, 0)]
                };
                assert_eq!(layers.split_off(expected.len()), after);
            }
            assert_eq!(layers.len(), expected.len(), "{drop_at:?}: {layers:?}");
            for ((when, layer), &(at, target)) in layers.into_iter().zip(expected) {
                assert_eq!(layer, target);
                assert!((at..=at + 1).contains(&when));
            }
            continue;
        }
        let a = if left == 4 { [0, 16] } else { [1, 0] };
        let b = [0, 32];
        let (first, second) = if local == Side::Left { (a, b) } else { (b, a) };
        let both = [a[0], a[1] | b[1]];
        let up = [0, 0];
        if drop_at.is_none() {
            assert_eq!(
                reports.split_off(9),
                [
                    (604, first),
                    (607, both),
                    (954, second),
                    (957, up),
                    (1104, first),
                    (1107, both),
                    (1154, second),
                    (1158, up)
                ]
            );
        }
        assert_eq!(
            reports.iter().map(|&(_, keys)| keys).collect::<Vec<_>>(),
            [up, first, both, second, up, first, up, first, up]
        );
        for ((when, _), expected) in
            reports[1..]
                .iter()
                .zip([first_press, second_press, 374, 437, 504, 511, 521, 528])
        {
            assert!(
                (expected..=expected + 1).contains(when),
                "lost {drop_at:?}, got {reports:?}"
            );
        }
    }
}

#[test]
fn dock_rejoin_requires_a_release_before_reusing_a_held_position() {
    for binding in [0xe0, hid_reports::names::MOMENTARY_LAYER + 1] {
        rejoin_with_held_key(binding);
    }
}

fn rejoin_with_held_key(binding: u16) {
    for (id, other, column, opposite) in [(9, 10, 2, 13), (10, 9, 13, 2)] {
        for disconnect in [Some(1), Some(3), None] {
            let mut events = Events::new();
            let mut map = [0; KEYS];
            map[COLUMNS + column] = binding;
            map[2 * COLUMNS + column] = 4;
            map[COLUMNS + opposite] = 5;
            events.keyboard.borrow_mut().configure_keymap(&map);
            let mut h = Harness::default();
            h.connect(&events);
            assert!(h.pad.resume());
            let mut session = Connection::encrypted(&mut events);
            session.subscribe(Input::Keyboard, true);
            let mut reports = Vec::new();
            let keys = |held, letter| slot(id, HAS_KEYS, &[0, held, letter, 0, 0]);
            let released = if disconnect.is_none() { 1120 } else { 122 };
            for now in 100..1150 {
                let events = session.events();
                h.relay.tick(now, events, &h.pad);
                let packet = match now {
                    100 => {
                        h.send(events, now, &[slot(other, HAS_KEYS, &[0; 5])])
                            .unwrap();
                        Some(keys(0, 0))
                    }
                    110 | 140 | 1000 | 1120 => Some(slot(other, HAS_KEYS, &[0, 4, 0, 0, 0])),
                    120 => Some(keys(4, 0)),
                    122 => disconnect.map(|cmd| slot(id, cmd, &[])),
                    1121 => {
                        if disconnect == Some(1) {
                            assert!((0..64).any(|_| h.read(events, now) == Some((id, 1))));
                        }
                        Some(slot(id, 2, &[]))
                    }
                    1122 => Some(keys(4, 0)),
                    1123 => Some(keys(4, 4)),
                    1124 => Some(keys(0, 4)),
                    1125 => Some(keys(4, 4)),
                    1126 => Some(keys(0, 4)),
                    1127 => Some(slot(other, HAS_KEYS, &[0; 5])),
                    1128 => Some(keys(0, 0)),
                    _ => None,
                };
                if let Some(packet) = packet {
                    h.send(events, now, &[packet]).unwrap();
                }
                if binding != 0xe0 {
                    let active = (120..released).contains(&now) || now == 1125;
                    assert_eq!(
                        events.keyboard.borrow().top_layer(),
                        u8::from(active),
                        "device {id} at {now}"
                    );
                }
                while session
                    .service(29, |kind, data| {
                        assert_eq!(kind, Input::Keyboard);
                        reports.push((now, data[0], data[1]));
                        Ok::<_, ()>(())
                    })
                    .unwrap()
                    != Progress::Idle
                {}
            }
            if binding != 0xe0 {
                continue;
            }
            assert_eq!(
                reports,
                [
                    (100, 0, 0),
                    (110, 0, 32),
                    (120, 1, 32),
                    (released, 0, 32),
                    (1123, 0, 48),
                    (1125, 1, 48),
                    (1126, 0, 48),
                    (1127, 0, 16),
                    (1128, 0, 0)
                ],
                "device {id}, disconnect {disconnect:?}"
            );
        }
    }
}

#[test]
fn powered_dock_waits_for_stable_pins_and_yields_to_usb() {
    use dygma_neuron_wireless::bridge::dock::{PoweredDock, StartupRoute::*};
    let pins = [false, true];
    for other in [[false, false], [true, false]] {
        let mut startup = PoweredDock::default();
        assert_eq!(startup.sample(0, pins, false), Wait);
        assert_eq!(startup.sample(1499, other, false), Wait);
        assert_eq!(startup.sample(1500, pins, false), Wait);
        assert_eq!(startup.sample(2999, pins, false), Wait);
        assert_eq!(startup.sample(3000, pins, false), Dock);
    }
    for (inputs, host) in [(pins, true), ([true, true], false)] {
        let mut startup = PoweredDock::default();
        assert_eq!(startup.sample(0, pins, false), Wait);
        assert_eq!(startup.sample(1500, inputs, host), Wired);
    }
    let mut late = PoweredDock::default();
    assert_eq!(late.sample(2501, pins, false), Wait);
    assert_eq!(late.sample(4001, pins, false), Wired);
}

#[test]
fn dock_reconnects_a_saved_slot_when_only_one_peer_reports_keys() {
    for (device, key, missing) in [(9, 2, 2), (10, 32, 1)] {
        for delay in [2, 49, 50, 51, 150, 1000] {
            check_slot_hold(device, key, missing, delay, true);
        }
        check_slot_hold(device, key, missing, 1000, false);
    }
}

fn check_slot_hold(device: u8, key: u8, missing: u8, delay: u32, keep_alive: bool) {
    let events = Events::new();
    let mut h = Harness {
        pad: Keypad::docked(),
        ..Harness::default()
    };
    h.connect(&events);
    let mut menu = core::pin::pin!(h.pad.choose([true, false, false, false, false]));
    assert!(poll_once(menu.as_mut()).is_pending());
    for (now, packet) in [
        (5, slot(device, HAS_KEYS, &[0; 5])),
        (6, slot(device, HAS_KEYS, &[key, 0, 0, 0, 0])),
        (6 + delay / 2, slot(device, 40, &[90])),
        (6 + delay, slot(device, HAS_KEYS, &[0; 5])),
    ] {
        if !keep_alive && now == 6 + delay / 2 {
            continue;
        }
        h.relay.tick(now, &events, &h.pad);
        if now <= 6 {
            assert!(poll_once(menu.as_mut()).is_pending());
        }
        let mut rx = [0; 2 + SLOT_SIZE];
        rx[..2].copy_from_slice(&[(2 + SLOT_SIZE) as u8, 3]);
        rx[2..].copy_from_slice(&packet);
        h.relay.clock(now, &events, &h.pad, &[2, 1]).unwrap();
        h.relay.clock(now, &events, &h.pad, &rx).unwrap();
        if now == 6 {
            assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Reconnect(0)));
            assert!(poll_once(h.pad.wait_ready()).is_ready());
        }
    }
    if !keep_alive {
        assert_eq!(h.pad.missing(), 3);
        return;
    }
    assert_eq!(h.pad.missing(), missing);
    h.relay.tick(7 + delay, &events, &h.pad);
    assert!(poll_once(h.pad.wait_ready()).is_ready());
}

#[test]
fn dock_idle_polls_preserve_holds_until_link_silence() {
    let events = Events::new();
    let mut h = Harness::default();
    h.connect(&events);
    assert!(h.pad.resume());
    let idle = |h: &mut Harness, now| {
        h.relay.tick(now, &events, &h.pad);
        h.relay.clock(now, &events, &h.pad, &[255, 255]).unwrap();
    };
    for now in (10..=5010).step_by(10) {
        idle(&mut h, now);
    }
    h.send(
        &events,
        5011,
        &[
            slot(9, HAS_KEYS, &[0, 4, 0, 0, 0]),
            slot(10, HAS_KEYS, &[0; 5]),
        ],
    )
    .unwrap();
    assert_eq!(h.pad.missing(), 0);
    for now in 5012..=5061 {
        idle(&mut h, now);
    }
    assert_eq!(h.pad.missing(), 0);
    h.relay.tick(5111, &events, &h.pad);
    assert_eq!(h.pad.missing(), 0);
    h.send(&events, 5112, &[slot(10, 3, &[])]).unwrap();
    idle(&mut h, 5113);
    assert_eq!(h.pad.missing(), 2);
    assert!(h.relay.telemetry().left.connected);
    assert!(!h.relay.telemetry().right.connected);
    h.relay.tick(6112, &events, &h.pad);
    assert_eq!(h.pad.missing(), 2);
    h.relay.tick(6113, &events, &h.pad);
    assert_eq!(h.pad.missing(), 3);
    assert_eq!(h.relay.telemetry(), Default::default());
}

#[test]
fn dock_holds_across_idle_polls_until_release_or_disconnect() {
    let layer = hid_reports::names::MOMENTARY_LAYER + 1;
    for (id, column) in [(9, 2), (10, 13)] {
        for binding in [0xe1, 42, layer] {
            let mut events = Events::new();
            let mut map = [0; KEYS];
            map[COLUMNS + column] = binding;
            events.keyboard.borrow_mut().configure_keymap(&map);
            let mut h = Harness::default();
            h.connect(&events);
            assert!(h.pad.resume());
            let mut session = Connection::encrypted(&mut events);
            session.subscribe(Input::Keyboard, true);
            let mut reports = Vec::new();
            for now in (10..=4050).step_by(10) {
                let events = session.events();
                h.relay.tick(now, events, &h.pad);
                match now {
                    10 => h
                        .send(
                            events,
                            now,
                            &[slot(9, HAS_KEYS, &[0; 5]), slot(10, HAS_KEYS, &[0; 5])],
                        )
                        .unwrap(),
                    20 | 2040 => h
                        .send(events, now, &[slot(id, HAS_KEYS, &[0, 4, 0, 0, 0])])
                        .unwrap(),
                    2020 => h.send(events, now, &[slot(id, HAS_KEYS, &[0; 5])]).unwrap(),
                    4040 => h.send(events, now, &[slot(id, 3, &[])]).unwrap(),
                    _ if now % 250 == 0 => h.relay.clock(now, events, &h.pad, &[255, 255]).unwrap(),
                    _ => {}
                }
                if binding == layer {
                    assert_eq!(
                        events.keyboard.borrow().top_layer(),
                        u8::from((20..2020).contains(&now) || (2040..4040).contains(&now))
                    );
                }
                while session
                    .service(29, |kind, data| {
                        assert_eq!(kind, Input::Keyboard);
                        reports.push((now, data.iter().any(|&v| v != 0)));
                        Ok::<_, ()>(())
                    })
                    .unwrap()
                    != Progress::Idle
                {}
            }
            if binding != layer {
                assert_eq!(
                    reports,
                    [
                        (10, false),
                        (20, true),
                        (2020, false),
                        (2040, true),
                        (4040, false)
                    ]
                );
            }
        }
    }
}

#[test]
fn leaving_menu_resends_host_state_to_both_peers_once() {
    let events = Events::new();
    let mut h = Harness::default();
    h.connect(&events);
    h.relay.tick(4, &events, &h.pad);
    for _ in 0..64 {
        if h.read(&events, 4).is_none() {
            break;
        }
    }
    assert!(h.pad.resume());
    h.send(
        &events,
        5,
        &[slot(9, HAS_KEYS, &[0; 5]), slot(10, HAS_KEYS, &[0; 5])],
    )
    .unwrap();
    let mut packets = Vec::new();
    for now in 6..90 {
        h.relay.tick(now, &events, &h.pad);
        if let Some(packet) = h.read(&events, now) {
            packets.push(packet);
        }
    }
    for id in [9, 10] {
        for cmd in [52, dygma_split_link::half_lighting::BRIGHTNESS, 21] {
            assert_eq!(
                packets.iter().filter(|&&p| p == (id, cmd)).count(),
                1,
                "{packets:?}"
            );
        }
    }
}

#[test]
fn dock_menu_retries_both_lights_once_after_startup() {
    let events = Events::new();
    let mut h = Harness::default();
    h.connect(&events);
    let mut modes = Vec::new();
    for now in 4..850 {
        h.relay.tick(now, &events, &h.pad);
        if let Some((id, 21)) = h.read(&events, now) {
            modes.push((id, now >= 304));
        }
    }
    modes.sort();
    assert_eq!(modes, [(9, false), (9, true), (10, false), (10, true)]);
}

#[test]
fn connected_menu_returns_to_typing_even_if_the_second_tap_is_lost() {
    for close in [Some(1), Some(2), None] {
        let mut events = Events::new();
        let mut map = [0; KEYS];
        map[0] = hid_reports::names::BLUETOOTH_PAIRING;
        map[2] = 4;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let mut session = Connection::encrypted(&mut events);
        session.subscribe(Input::Keyboard, true);
        let events = session.events();
        let mut h = Harness {
            pad: Keypad::docked(),
            ..Harness::default()
        };
        h.connect(events);
        let occupied = [true, true, false, false, false];
        let press = |h: &mut Harness, now, bits| {
            h.send(events, now, &[slot(9, HAS_KEYS, &[bits, 0, 0, 0, 0])])
                .unwrap();
        };
        {
            let mut menu = core::pin::pin!(h.pad.choose(occupied));
            assert!(poll_once(menu.as_mut()).is_pending());
            for (now, bits) in [(5, 0), (6, 2)] {
                h.relay.clock(now, events, &h.pad, &[2, 1]).unwrap();
                let mut rx = vec![(2 + SLOT_SIZE) as u8, 3];
                rx.extend_from_slice(&slot(9, HAS_KEYS, &[bits, 0, 0, 0, 0]));
                h.relay.clock(now, events, &h.pad, &rx).unwrap();
            }
            assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Reconnect(0)));
        }
        assert!(h.pad.resume());
        press(&mut h, 7, 0);
        for now in 8..100 {
            h.relay.tick(now, events, &h.pad);
            h.read(events, now);
        }
        press(&mut h, 100, 1);
        press(&mut h, 101, 0);
        let mut modes = [Vec::new(), Vec::new()];
        for now in 102..=16_100 {
            h.relay.tick(now, events, &h.pad);
            if now % 250 == 0 {
                h.relay.clock(now, events, &h.pad, &[255, 255]).unwrap();
            }
            if let Some(key) = close {
                if now == 5010 {
                    press(&mut h, now, key);
                }
                if now == 5050 {
                    press(&mut h, now, 0);
                }
            }
            if let Some((hand, command)) = h.read(events, now) {
                assert_eq!(command, 21);
                let packet =
                    Packet::from_spi_slot(h.relay.response()[2..].try_into().unwrap()).unwrap();
                modes[usize::from(hand - 9)].push(packet.payload.to_vec());
            }
            assert!(poll_once(h.pad.wait_for_usb()).is_pending());
            assert!(poll_once(h.pad.wait_for_cancel()).is_pending());
        }
        press(&mut h, 16_101, 4);
        press(&mut h, 16_102, 0);
        let mut reports = Vec::new();
        while session
            .service(29, |_, data| {
                reports.push(data.iter().any(|&v| v != 0));
                Ok::<_, ()>(())
            })
            .unwrap()
            != Progress::Idle
        {}
        assert!(reports.ends_with(&[true, false]), "{reports:?}");
        for hand in modes {
            assert_eq!(hand.len(), 2, "{close:?} {hand:?}");
            assert_eq!(
                hand[0],
                [0xd4, 0x8e, 0x80, 0x1f, 0, 0, 0, 20, 3, 0, 6, 0, 0]
            );
            assert_eq!(hand[1][..4], 0x244792f5u32.to_le_bytes());
        }
    }
}

#[test]
fn dock_accepts_late_probe_replies_until_link_timeout() {
    for device in [9, 10] {
        for delay in [99, 100, 101, 999, 1000] {
            let events = Events::new();
            let mut h = Harness::default();
            let start = u32::MAX - 50;
            assert_eq!(h.read(&events, start), Some((8, 1)));
            let now = start.wrapping_add(delay);
            h.send(&events, now, &[slot(device, 2, &[])]).unwrap();
            let expected = if delay < 1000 { 2 } else { 1 };
            assert_eq!(
                h.read(&events, now),
                Some((device, expected)),
                "delay {delay}"
            );
        }
    }
}

#[test]
fn dock_retries_menu_for_each_hand_even_when_the_other_is_late() {
    for first in [9, 10] {
        let events = Events::new();
        let mut h = Harness::default();
        assert_eq!(h.read(&events, 0), Some((8, 1)));
        let mut modes = Vec::new();
        for now in 1..950 {
            h.relay.tick(now, &events, &h.pad);
            if now == 1 || now == 501 {
                let device = if now == 1 { first } else { 19 - first };
                h.send(&events, now, &[slot(device, 2, &[])]).unwrap();
            }
            if let Some((device, 21)) = h.read(&events, now) {
                modes.push((device, now / 250));
            }
        }
        assert_eq!(
            modes,
            [(first, 0), (first, 1), (19 - first, 2), (19 - first, 3)]
        );
    }
}

#[test]
fn dock_disconnect_retires_the_answered_probe() {
    let events = Events::new();
    let mut h = Harness::default();
    assert_eq!(h.read(&events, 0), Some((8, 1)));
    h.send(&events, 120, &[slot(9, 2, &[])]).unwrap();
    assert_eq!(h.read(&events, 121), Some((9, 2)));
    h.send(&events, 122, &[slot(9, 3, &[])]).unwrap();
    h.send(&events, 123, &[slot(9, 2, &[])]).unwrap();
    assert!(!h.relay.telemetry().left.connected);
    assert_eq!(h.read(&events, 124), Some((9, 1)));
}

#[test]
fn powered_dock_selects_a_saved_host_without_refreshing_the_link() {
    let events = Events::new();
    let mut h = Harness {
        pad: Keypad::docked(),
        ..Harness::default()
    };
    h.connect(&events);
    assert!(poll_once(h.pad.choose([true; 5])).is_pending());
    let mut modes = [Vec::new(), Vec::new()];
    for now in 4..850 {
        match now {
            50 | 460 => h.send(&events, now, &[slot(9, HAS_KEYS, &[0; 5])]).unwrap(),
            450 => h
                .send(&events, now, &[slot(9, HAS_KEYS, &[2, 0, 0, 0, 0])])
                .unwrap(),
            520 => assert!(h.pad.resume()),
            _ => (),
        }
        h.relay.tick(now, &events, &h.pad);
        if let Some((device, cmd)) = h.read(&events, now) {
            if now >= 450 {
                assert_eq!(cmd, 21, "unexpected command at {now}");
            }
            if cmd == 21 {
                let packet =
                    Packet::from_spi_slot(h.relay.response()[2..].try_into().unwrap()).unwrap();
                modes[usize::from(device - 9)].push(packet.payload.to_vec());
            }
        }
    }
    for hand in modes {
        assert_eq!(hand.len(), 3, "{hand:?}");
        for menu in &hand[..2] {
            assert_eq!(menu[..4], 0x1f808ed4u32.to_le_bytes());
        }
        assert_eq!(hand[0][8..], [31, 5, 6, 0, 0]);
        assert_eq!(hand[1][8..], [31, 5, 0, 0, 0]);
        assert_eq!(hand[2][..4], 0x244792f5u32.to_le_bytes());
    }
}

#[test]
fn direct_dock_uses_the_navigation_layer_offline_and_never_types_the_selector() {
    use dygma_neuron_wireless::bluetooth::Endpoint;
    use dygma_protocol::bluetooth_lights::{BLUE, BREATHE, GREEN, RED, WHITE};
    let mut events = Events::new();
    events.load_settings(&mut keyboard_settings::Configuration::new());
    events.enable_bluetooth_controls();
    let mut h = Harness {
        pad: Keypad::direct(true),
        ..Default::default()
    };
    let saved = [false, true, false, false, false];
    h.pad.start(saved, 0, 0);
    let endpoint = Endpoint::new(&mut events);
    let events = endpoint.events();
    h.connect(events);
    let scan = |h: &mut Harness, now, left, right| {
        h.relay.tick(now, events, &h.pad);
        h.send(
            events,
            now,
            &[
                slot(9, HAS_KEYS, &[left, 0, 0, 0, 0]),
                slot(10, HAS_KEYS, &[0, 0, 0, 0, right]),
            ],
        )
        .unwrap();
        h.relay.tick(now + 1, events, &h.pad);
    };
    let lights = || {
        let display = events.display.borrow();
        [Side::Left, Side::Right].map(|side| {
            dygma_split_link::half_lighting::indicator_bytes(
                display.state.indicators.as_ref().unwrap(),
                side,
            )
        })
    };
    scan(&mut h, 4, 0, 0);
    assert_eq!(lights()[0][17] >> 4, BREATHE | RED);
    assert_eq!(lights()[1][17] & 15, BLUE);
    scan(&mut h, 10, 0, 8);
    scan(&mut h, 40, 0, 0);
    assert_eq!(events.keyboard.borrow().top_layer(), 1);
    assert_eq!(lights()[0][0] >> 4, BLUE);
    assert_eq!(lights()[0][1] & 15, WHITE);
    assert_eq!(lights()[0][1] >> 4, BLUE);
    scan(&mut h, 50, 4, 0);
    assert!(poll_once(h.pad.choose(saved)).is_pending());
    scan(&mut h, 80, 0, 0);
    assert_eq!(
        poll_once(h.pad.choose(saved)),
        Poll::Ready(Choice::Reconnect(1))
    );
    scan(&mut h, 90, 2, 0);
    assert_eq!(lights()[0][17] >> 4, BREATHE | WHITE);
    let mut host = endpoint.encrypted();
    host.subscribe(Input::Keyboard, true);
    assert!(h.pad.resume());
    scan(&mut h, 100, 2, 0);
    scan(&mut h, 110, 0, 0);
    assert_eq!(lights()[0][17] >> 4, 0);
    while host
        .service(29, |_, bytes| {
            assert!(bytes.iter().all(|&v| v == 0));
            Ok::<_, ()>(())
        })
        .unwrap()
        != Progress::Idle
    {}
    scan(&mut h, 125, 0, 8);
    scan(&mut h, 145, 0, 0);
    assert_eq!(lights()[0][1] & 15, GREEN);
    scan(&mut h, 155, 4, 0);
    scan(&mut h, 180, 0, 0);
    assert!(poll_once(h.pad.wait_for_usb()).is_ready());
    drop(host);
    h.pad.ended(saved);
    assert!(poll_once(h.pad.choose(saved)).is_pending());
    scan(&mut h, 200, 0, 0);
    assert_eq!(lights()[0][17] >> 4, BREATHE | RED);
}

#[test]
fn holding_the_slot_key_clears_only_the_saved_slot_without_a_second_timer() {
    let mut events = Events::new();
    events.load_settings(&mut keyboard_settings::Configuration::new());
    events.enable_bluetooth_controls();
    let mut h = Harness {
        pad: Keypad::direct(true),
        ..Default::default()
    };
    let saved = [true; 5];
    h.pad.start(saved, 2, 0);
    assert_eq!(
        poll_once(h.pad.choose(saved)),
        Poll::Ready(Choice::Reconnect(2))
    );
    h.connect(&events);
    assert!(h.pad.resume());
    events.set_configured(true);
    for now in 4..400 {
        h.relay.tick(now, &events, &h.pad);
        let nav = if (20..40).contains(&now) { 8 } else { 0 };
        let bt = if (100..350).contains(&now) { 32 } else { 0 };
        h.send(
            &events,
            now,
            &[
                slot(9, HAS_KEYS, &[bt, 0, 0, 0, 0]),
                slot(10, HAS_KEYS, &[0, 0, 0, 0, nav]),
            ],
        )
        .unwrap();
        if now < 300 {
            assert!(poll_once(h.pad.wait_clear()).is_pending());
        }
        if now == 301 {
            assert_eq!(poll_once(h.pad.wait_clear()), Poll::Ready(4));
            h.pad.cleared(4);
        }
    }
    assert!(h.pad.connected());
    assert!(poll_once(h.pad.wait_for_usb()).is_pending());
    assert!(poll_once(h.pad.wait_clear()).is_pending());
}
