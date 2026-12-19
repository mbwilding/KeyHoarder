use super::Io;
use dygma_neuron_wireless::bridge::Bridge;
use dygma_protocol::{HAS_KEYS, Packet, SLOT_SIZE, Side, spi::MAX_TRANSFER};
use dygma_split_link::wired::Port;
use embassy_usb::driver::Event;

const HID_IN: u8 = 0x83;
const LEFT: Port = Port::Two;
const RIGHT: Port = Port::One;
const CTRL: &[u8] = &[0, 0, 0, 0, 1];
const P: &[u8] = &[0, 4, 0, 0, 0];
const UP: &[u8] = &[0; 5];

fn response(bridge: &Bridge, port: Port) -> Vec<u8> {
    let mut tx = [0; MAX_TRANSFER];
    let len = bridge.response(port, &mut tx);
    tx[..len].to_vec()
}

pub(super) fn frame(port: Port, command: u8, payloads: &[&[u8]]) -> Vec<u8> {
    let mut frame = vec![(2 + SLOT_SIZE * payloads.len()) as u8, 3];
    for (i, payload) in payloads.iter().enumerate() {
        let packet = Packet {
            command,
            device: if port == LEFT { 1 } else { 2 },
            more: i + 1 < payloads.len(),
            payload,
        };
        frame.extend(packet.to_spi_slot().unwrap());
    }
    frame
}

pub(super) fn send(bridge: &Bridge, port: Port, ms: u32, command: u8, payloads: &[&[u8]]) {
    let frame = frame(port, command, payloads);
    bridge.transfer(port, ms, &[2, 1]).unwrap();
    assert_eq!(response(bridge, port), [2, 0x80]);
    bridge.transfer(port, ms, &frame).unwrap();
    assert_eq!(response(bridge, port), [2, 0x80]);
}

pub(super) fn read(bridge: &Bridge, port: Port, ms: u32, command: u8) -> Vec<u8> {
    bridge.transfer(port, ms, &[2, 2]).unwrap();
    let reply = response(bridge, port);
    assert_eq!(&reply[..2], &[34, 3]);
    let packet = Packet::from_spi_slot(reply[2..].try_into().unwrap()).unwrap();
    assert_eq!((packet.device, packet.command), (5, command));
    bridge.transfer(port, ms, &[0; 34]).unwrap();
    packet.payload.to_vec()
}

pub(super) fn connect(bridge: &Bridge, port: Port, ms: u32) -> Vec<u8> {
    send(bridge, port, ms, 1, &[&[]]);
    read(bridge, port, ms, 1);
    send(bridge, port, ms, 2, &[&[]]);
    read(bridge, port, ms, 2);
    read(bridge, port, ms, 51);
    read(bridge, port, ms, 52)
}

pub(super) fn reports(io: &Io, poll: &mut dyn FnMut(), keys: &[(u8, u8)]) {
    poll();
    for &(modifier, key_bits) in keys {
        let mut expected = [0; 30];
        expected[0] = 1;
        expected[1] = modifier;
        expected[4] = key_bits;
        assert_eq!(io.recv(HID_IN).unwrap(), expected);
    }
    assert_eq!(io.recv(HID_IN), None);
}

#[test]
fn disconnect_during_ctrl_p_releases_only_the_missing_half_on_usb() {
    super::session(|io, events, poll| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        assert_eq!(connect(&bridge, LEFT, 0), [1, 0, 1, 0]);
        assert_eq!(connect(&bridge, RIGHT, 0), [1, 0, 1, 0]);
        read(&bridge, LEFT, 0, 51);
        read(&bridge, LEFT, 0, 52);

        send(&bridge, LEFT, 1, HAS_KEYS, &[CTRL]);
        reports(io, poll, &[(1, 0)]);
        send(&bridge, RIGHT, 101, HAS_KEYS, &[P]);
        reports(io, poll, &[(1, 8)]);

        bridge.tick(1001, [true, false]);
        assert_eq!(bridge.connected(LEFT), None);
        assert_eq!(bridge.connected(RIGHT), Some(Side::Right));
        reports(io, poll, &[(0, 8)]);
        assert_eq!(read(&bridge, RIGHT, 1001, 52), [1, 0, 0, 0]);
        send(&bridge, RIGHT, 1002, HAS_KEYS, &[UP]);
        reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn full_transfer_preserves_two_short_taps_in_order() {
    super::session(|io, events, poll| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true, false]);
        connect(&bridge, RIGHT, 0);
        send(&bridge, RIGHT, 1, HAS_KEYS, &[P, UP, P, UP]);
        reports(io, poll, &[(0, 8), (0, 0), (0, 8), (0, 0)]);
    });
}

#[test]
fn timeout_discards_logical_reply_and_requires_a_new_handshake() {
    super::session(|io, events, poll| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [false, true]);
        connect(&bridge, LEFT, 0);
        send(&bridge, LEFT, 1, HAS_KEYS, &[CTRL]);
        reports(io, poll, &[(1, 0)]);

        send(&bridge, LEFT, 2, 53, &[&[0]]);
        bridge.transfer(LEFT, 2, &[2, 2]).unwrap();
        assert_eq!(&response(&bridge, LEFT)[..3], &[34, 3, 52]);
        bridge.tick(1001, [false, true]);
        assert_eq!(bridge.connected(LEFT), Some(Side::Left));
        reports(io, poll, &[]);
        bridge.tick(1002, [false, true]);
        assert_eq!(response(&bridge, LEFT), [2, 0x82]);
        reports(io, poll, &[(0, 0)]);

        send(&bridge, LEFT, 1003, HAS_KEYS, &[CTRL]);
        reports(io, poll, &[]);
        connect(&bridge, LEFT, 1004);
        send(&bridge, LEFT, 1005, HAS_KEYS, &[CTRL, UP]);
        reports(io, poll, &[(1, 0), (0, 0)]);
    });
}

#[test]
fn usb_suspend_and_resume_update_the_half_without_replaying_a_tap() {
    super::session(|io, events, poll| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true, false]);
        assert_eq!(connect(&bridge, RIGHT, 0), [1, 0, 0, 0]);
        io.event(Event::Suspend);
        poll();
        bridge.tick(1, [true, false]);
        assert_eq!(read(&bridge, RIGHT, 1, 52), [0; 4]);
        send(&bridge, RIGHT, 2, HAS_KEYS, &[P, UP]);
        reports(io, poll, &[]);

        io.event(Event::Resume);
        poll();
        super::released(io);
        bridge.tick(3, [true, false]);
        assert_eq!(read(&bridge, RIGHT, 3, 52), [1, 0, 0, 0]);
        reports(io, poll, &[]);
    });
}

#[test]
fn idle_ticks_preserve_queued_taps_and_resume_rescans_held_keys() {
    super::session(|io, events, poll| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        connect(&bridge, RIGHT, 0);
        for ms in 1..=3 {
            send(&bridge, RIGHT, ms, HAS_KEYS, &[P, UP, P, UP]);
        }
        send(&bridge, RIGHT, 4, HAS_KEYS, &[P]);
        bridge.tick(5, [true; 2]);
        let mut expected = [(0, 8), (0, 0)].repeat(6);
        expected.push((0, 8));
        reports(io, poll, &expected);
        io.event(Event::Suspend);
        poll();
        io.event(Event::Resume);
        poll();
        super::released(io);
        bridge.tick(6, [true; 2]);
        reports(io, poll, &[(0, 8)]);
    });
}

#[test]
fn focus_interval_reaches_both_sockets_without_reset_pairing_or_upgrade() {
    super::session(|io, events, poll| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        connect(&bridge, LEFT, 0);
        connect(&bridge, RIGHT, 0);
        let mut request = |line: &str| super::request(io, poll, line);
        assert_eq!(request("hardware.keyscanInterval\n"), b"15 ");
        assert_eq!(request("hardware.side_power\n"), b"0 ");
        for line in [
            "hardware.side_power 0\n",
            "hardware.side_power 1\n",
            "wireless.rf.syncPairing\n",
            "upgrade.start\n",
            "upgrade.neuron\n",
            "upgrade.end\n",
        ] {
            assert!(request(line).is_empty());
        }
        assert_eq!(request("hardware.side_power\n"), b"0 ");
        assert_eq!(request("upgrade.keyscanner.isConnected 0\n"), b"false ");
        assert_eq!(request("upgrade.keyscanner.isConnected 1\n"), b"false ");
        assert!(request("hardware.keyscanInterval 42\n").is_empty());
        assert!(request("hardware.keyscanInterval 256\n").is_empty());
        assert_eq!(request("hardware.keyscanInterval\n"), b"0 ");
        assert!(request("hardware.keyscanInterval 298\n").is_empty());
        assert!(request("hardware.keyscanInterval 11 12\n").is_empty());
        assert_eq!(request("hardware.keyscanInterval\n"), b"42 ");
        bridge.tick(1, [true; 2]);
        read(&bridge, LEFT, 1, 51);
        read(&bridge, LEFT, 1, 52);
        for port in [RIGHT, LEFT] {
            assert_eq!(read(&bridge, port, 2, 11), [42]);
            bridge.transfer(port, 2, &[0xff; 2]).unwrap();
            assert_eq!(response(&bridge, port), [2, 0x85]);
            assert_eq!(read(&bridge, port, 2, 23)[0], 0);
        }
        send(&bridge, LEFT, 3, HAS_KEYS, &[CTRL]);
        reports(io, poll, &[(1, 0)]);
        send(&bridge, RIGHT, 4, HAS_KEYS, &[P]);
        reports(io, poll, &[(1, 8)]);
    });
}

#[test]
fn pending_ctrl_p_preserves_both_release_orders_through_stalls_and_overflow() {
    let keyboard = |ctrl: bool, p: bool, esc: bool| {
        let mut data = vec![0; 30];
        data[0] = 1;
        data[1] = u8::from(ctrl);
        data[4] = u8::from(p) << 3;
        data[7] = u8::from(esc) << 1;
        data
    };
    for ctrl_first in [true, false] {
        for taps in [119, 123, 125, 239, 242] {
            super::session(|io, events, poll| {
                let bridge = Bridge::new(events);
                bridge.tick(0, [true; 2]);
                connect(&bridge, LEFT, 0);
                connect(&bridge, RIGHT, 0);
                io.limit_in(HID_IN, 0);
                send(&bridge, RIGHT, 1, HAS_KEYS, &[P]);
                poll();
                send(&bridge, LEFT, 2, HAS_KEYS, &[CTRL]);
                let mut expected = vec![keyboard(false, true, false), keyboard(true, true, false)];
                for i in 0..taps {
                    send(&bridge, LEFT, 3 + i, HAS_KEYS, &[&[1, 0, 0, 0, 1], CTRL]);
                    poll();
                    expected.extend([keyboard(true, true, true), keyboard(true, true, false)]);
                }
                if taps == 242 {
                    expected = vec![
                        keyboard(false, false, false),
                        vec![3, 0, 0, 0, 0, 0, 0, 0, 0],
                        vec![2, 0, 0, 0, 0, 0],
                        vec![4, 0],
                        keyboard(true, false, false),
                        keyboard(true, true, false),
                    ];
                }
                let order = if ctrl_first {
                    [LEFT, RIGHT]
                } else {
                    [RIGHT, LEFT]
                };
                send(&bridge, order[0], taps + 3, HAS_KEYS, &[UP]);
                poll();
                send(&bridge, order[1], taps + 4, HAS_KEYS, &[UP]);
                poll();
                expected.extend([
                    keyboard(!ctrl_first, ctrl_first, false),
                    keyboard(false, false, false),
                ]);
                assert_eq!(io.recv(HID_IN), None);
                io.limit_in(HID_IN, 1);
                for (index, report) in expected.into_iter().enumerate() {
                    poll();
                    assert_eq!(
                        io.recv(HID_IN),
                        Some(report),
                        "ctrl_first={ctrl_first} taps={taps} index={index}"
                    );
                }
                poll();
                assert_eq!(io.recv(HID_IN), None);
            });
        }
    }
}

#[test]
fn bounded_lens_delivery_preserves_ctrl_p_in_both_release_orders() {
    use hid_reports::Key;
    const BEFORE_RELEASE: u32 = 246;
    for ctrl_first in [true, false] {
        super::session(|io, events, poll| {
            let bridge = Bridge::new(events);
            bridge.tick(0, [true; 2]);
            connect(&bridge, LEFT, 0);
            connect(&bridge, RIGHT, 0);
            let mut map = [0; 16];
            map[0] = 54114;
            map[1] = Key::Esc as u16;
            map[2] = Key::LCtrl as u16;
            map[15] = Key::P as u16;
            super::lighting::map_keys(io, poll, &map);
            io.limit_in(HID_IN, 0);
            send(&bridge, RIGHT, 1, HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
            poll();
            let left = |ms, bits| send(&bridge, LEFT, ms, HAS_KEYS, &[&[bits, 0, 0, 0, 0]]);
            left(2, 5);
            left(3, 4);
            for i in 0..(BEFORE_RELEASE - 2) / 2 {
                left(4 + 2 * i, 6);
                left(5 + 2 * i, 4);
            }
            let order = if ctrl_first {
                [LEFT, RIGHT]
            } else {
                [RIGHT, LEFT]
            };
            send(&bridge, order[0], BEFORE_RELEASE + 2, HAS_KEYS, &[UP]);
            send(&bridge, order[1], BEFORE_RELEASE + 3, HAS_KEYS, &[UP]);
            poll();
            assert_eq!(io.recv(HID_IN), None);
            io.limit_in(HID_IN, 1);
            for index in 0..BEFORE_RELEASE + 2 {
                poll();
                let mut expected = [0; 30];
                expected[0] = 1;
                expected[1] = u8::from(
                    (1..BEFORE_RELEASE).contains(&index)
                        || (index == BEFORE_RELEASE && !ctrl_first),
                );
                expected[4] =
                    u8::from(index < BEFORE_RELEASE || (index == BEFORE_RELEASE && ctrl_first))
                        << 3;
                expected[7] = u8::from((2..BEFORE_RELEASE).contains(&index) && index % 2 == 0) << 1;
                assert_eq!(io.recv(HID_IN).unwrap(), expected);
                if index == 3 || index == 7 {
                    poll();
                    super::lighting::lens(io, 4, if index == 3 { 2 } else { 0 });
                }
            }
            poll();
            assert_eq!(io.recv(HID_IN), None);
        });
    }
}
