use dygma_protocol::{Error, Packet, Side};
use dygma_split_link::wired::{
    Port::{self, One, Two},
    Wired,
};

fn packet(device: u8, command: u8, payload: &[u8]) -> Packet<'_> {
    Packet {
        device,
        command,
        payload,
        more: false,
    }
}

fn connect(wired: &mut Wired, port: Port, device: u8, ms: u32) {
    wired.receive(port, ms, packet(device, 1, &[])).unwrap();
    assert_eq!(wired.pop(port), Some(packet(5, 1, &[])));
    wired.receive(port, ms, packet(device, 2, &[])).unwrap();
}

#[test]
fn probes_retry_from_dispatch_and_accept_late_replies() {
    let mut wired = Wired::default();
    wired.receive(One, 0, packet(2, 2, &[])).unwrap();
    assert_eq!(wired.bound(One), Some(Side::Right));
    assert_eq!(wired.connected(One), None);
    wired.tick(240);
    assert_eq!(wired.peek(One), Some(packet(5, 1, &[])));
    assert_eq!(wired.pop(One), Some(packet(5, 1, &[])));
    assert_eq!(wired.pop(One), None);
    wired.tick(339);
    assert_eq!(wired.pop(One), None);
    wired.tick(340);
    assert_eq!(wired.pop(One), Some(packet(5, 1, &[])));
    wired.receive(One, 440, packet(2, 2, &[])).unwrap();
    assert_eq!(wired.connected(One), Some(Side::Right));
    assert_eq!(
        wired.pop(One),
        Some(Packet {
            more: true,
            ..packet(5, 2, &[])
        })
    );
}

#[test]
fn connection_ack_is_local_then_configuration_and_status_are_broadcast() {
    let mut wired = Wired::default();
    wired.set_host_connected(true);
    connect(&mut wired, One, 2, 0);
    for _ in 0..3 {
        wired.pop(One).unwrap();
    }
    connect(&mut wired, Two, 1, 1);
    assert_eq!(
        wired.pop(Two),
        Some(Packet {
            more: true,
            ..packet(5, 2, &[])
        })
    );
    for port in [One, Two] {
        assert_eq!(
            wired.pop(port),
            Some(Packet {
                more: true,
                ..packet(5, 51, &[0])
            })
        );
        assert_eq!(wired.pop(port), Some(packet(5, 52, &[1, 0, 0, 0])));
        assert_eq!(wired.pop(port), None);
    }
    wired.set_both_wired(true);
    assert_eq!(wired.pop(One), Some(packet(5, 52, &[1, 0, 1, 0])));
    wired.set_host_connected(false);
    for _ in 0..100 {
        wired.receive(Two, 2, packet(1, 53, &[0])).unwrap();
    }
    for port in [One, Two] {
        assert_eq!(wired.pop(port), Some(packet(5, 52, &[0, 0, 1, 0])));
        assert_eq!(wired.pop(port), None);
    }
    wired.receive(Two, 3, packet(1, 53, &[0])).unwrap();
    assert_eq!(wired.pop(One), Some(packet(5, 52, &[0, 0, 1, 0])));
}

#[test]
fn polling_keeps_one_port_alive_across_timer_wrap() {
    let mut wired = Wired::default();
    let start = u32::MAX - 99;
    connect(&mut wired, One, 2, start);
    connect(&mut wired, Two, 1, start);
    wired.receive(One, start, packet(2, 10, &[1; 5])).unwrap();
    wired.receive(Two, start, packet(1, 10, &[2; 5])).unwrap();
    wired.activity(Two, 899);
    assert_eq!(wired.matrix().rows(), [0x8002; 5]);
    wired.tick(900);
    assert_eq!(wired.bound(One), None);
    assert_eq!(wired.pop(One), None);
    assert_eq!(wired.matrix().rows(), [2; 5]);
    wired.receive(One, 901, packet(2, 10, &[1; 5])).unwrap();
    assert_eq!(wired.matrix().rows(), [2; 5]);
    assert_eq!(wired.connected(One), None);
}

#[test]
fn restart_releases_keys_and_cancels_pending_actions() {
    let mut wired = Wired::default();
    connect(&mut wired, One, 1, 0);
    wired.receive(One, 1, packet(1, 10, &[1; 5])).unwrap();
    wired.receive(One, 2, packet(1, 1, &[])).unwrap();
    assert_eq!(wired.matrix().rows(), [0; 5]);
    assert_eq!(wired.connected(One), None);
    assert_eq!(wired.pop(One), Some(packet(5, 1, &[])));
    assert_eq!(wired.pop(One), None);
    wired.receive(One, 3, packet(1, 2, &[])).unwrap();
    assert_eq!(wired.connected(One), Some(Side::Left));
}

#[test]
fn a_fast_rejoin_waits_for_real_keys_but_cannot_extend_the_deadline() {
    let mut wired = Wired::default();
    let start = u32::MAX - 5;
    let send = |wired: &mut Wired, offset, command, data: &[u8]| {
        wired
            .receive(One, start.wrapping_add(offset), packet(1, command, data))
            .unwrap();
    };
    let join = |wired: &mut Wired, offset| {
        assert_eq!(wired.pop(One), Some(packet(5, 1, &[])));
        send(wired, offset, 2, dygma_protocol::FAST_WIRED);
    };
    send(&mut wired, 0, 1, &[]);
    join(&mut wired, 1);
    send(&mut wired, 2, 10, &[1; 5]);
    send(&mut wired, 3, 1, &[]);
    join(&mut wired, 4);
    send(&mut wired, 9, 1, &[]);
    join(&mut wired, 10);
    wired.tick(start.wrapping_add(14));
    assert_eq!(wired.matrix().rows(), [1; 5]);
    wired.tick(start.wrapping_add(15));
    assert_eq!(wired.matrix().rows(), [0; 5]);

    send(&mut wired, 16, 10, &[1; 5]);
    send(&mut wired, 17, 1, &[]);
    join(&mut wired, 18);
    send(&mut wired, 19, 10, &[2; 5]);
    wired.tick(start.wrapping_add(30));
    assert_eq!(wired.matrix().rows(), [2; 5]);
    send(&mut wired, 31, 1, &[]);
    send(&mut wired, 32, 3, &[]);
    assert_eq!(wired.matrix().rows(), [0; 5]);
}

#[test]
fn invalid_sources_and_short_reports_cannot_inject_keys() {
    let mut wired = Wired::default();
    connect(&mut wired, One, 1, 0);
    for device in [1, 3, 4, 5, 9, 10] {
        assert_eq!(
            wired.receive(Two, 1, packet(device, 10, &[1; 5])),
            Err(Error::UnexpectedDevice)
        );
    }
    assert_eq!(wired.bound(Two), None);
    assert_eq!(
        wired.receive(One, 2, packet(1, 10, &[1; 4])),
        Err(Error::InvalidLength)
    );
    assert_eq!(wired.connected(One), Some(Side::Left));
    assert_eq!(
        wired.receive(One, 3, packet(2, 10, &[1; 5])),
        Err(Error::UnexpectedDevice)
    );
    assert_eq!(wired.bound(One), None);
    assert_eq!(wired.matrix().rows(), [0; 5]);
}

#[test]
fn battery_confirmation_is_per_side_and_resets_on_a_changed_sample() {
    let mut wired = Wired::default();
    connect(&mut wired, Two, 1, 0);
    connect(&mut wired, One, 2, 0);
    for (port, device) in [(Two, 1), (One, 2)] {
        for status in [1, 1, 1, 0, 2, 2, 2] {
            wired
                .receive(port, 1, packet(device, 41, &[status]))
                .unwrap();
        }
    }
    let t = wired.telemetry();
    assert!(t.left.connected && t.right.connected);
    assert_eq!((t.left.status, t.right.status), (None, None));
    wired.receive(Two, 2, packet(1, 41, &[2])).unwrap();
    wired.receive(One, 2, packet(2, 41, &[2])).unwrap();
    assert_eq!(wired.telemetry().left.status, None);
    assert_eq!(wired.telemetry().right.status, Some(2));
    wired.receive(Two, 3, packet(1, 41, &[2])).unwrap();
    wired.receive(Two, 4, packet(1, 41, &[1])).unwrap();
    assert_eq!(wired.telemetry().left.status, Some(2));
    wired.receive(One, 5, packet(2, 1, &[])).unwrap();
    assert_eq!(wired.telemetry().right.status, None);
    wired.receive(Two, 6, packet(1, 3, &[])).unwrap();
    assert!(wired.telemetry().right.connected);
    wired.receive(One, 7, packet(2, 3, &[])).unwrap();
    assert_eq!(wired.telemetry(), Default::default());
}

#[test]
fn malformed_telemetry_does_not_overwrite_valid_reports() {
    let mut wired = Wired::default();
    connect(&mut wired, One, 1, 0);
    wired.receive(One, 1, packet(1, 0, &[1; 4])).unwrap();
    assert_eq!(wired.telemetry().left.version, None);
    wired.receive(One, 1, packet(1, 6, &[4, 3, 2, 1])).unwrap();
    wired.receive(One, 1, packet(1, 40, &[67, 0, 15])).unwrap();
    assert_eq!(wired.telemetry().left.version, Some(0x01020304));
    assert_eq!(wired.telemetry().left.level, Some(67));
    let before = wired.telemetry();
    for command in [6, 40, 41] {
        for payload in [&[][..], &[7, 8]] {
            assert_eq!(
                wired.receive(One, 2, packet(1, command, payload)),
                Err(Error::InvalidLength)
            );
            assert_eq!(wired.telemetry(), before);
        }
    }
}

#[test]
fn keyscan_follows_handshake_and_does_not_follow_reconnected_peers() {
    let mut wired = Wired::default();
    connect(&mut wired, One, 2, 0);
    wired.receive(Two, 0, packet(1, 1, &[])).unwrap();
    wired.set_keyscan_interval(15);
    wired.set_keyscan_interval(255);
    for id in [2, 51, 52] {
        let reply = wired.pop(One).unwrap();
        assert_eq!(reply.command, id);
        assert!(reply.more);
    }
    assert_eq!(wired.peek(One), Some(packet(5, 11, &[255])));
    assert_eq!(wired.pop(One), Some(packet(5, 11, &[255])));
    assert_eq!(wired.pop(One), None);
    wired.pop(Two).unwrap();
    wired.receive(Two, 1, packet(1, 2, &[])).unwrap();
    for id in [2, 51, 52] {
        assert_eq!(wired.pop(Two).unwrap().command, id);
    }
    assert_eq!(wired.pop(Two), None);
    wired.set_keyscan_interval(0);
    wired.disconnect(Two);
    connect(&mut wired, Two, 1, 2);
    for id in [2, 51, 52] {
        assert_eq!(wired.pop(Two).unwrap().command, id);
    }
    assert_eq!(wired.pop(Two), None);
    assert_eq!(wired.pop(One).unwrap().command, 51);
    assert_eq!(wired.pop(One).unwrap().command, 52);
    assert_eq!(wired.pop(One), Some(packet(5, 11, &[0])));
}

#[test]
fn fast_timeout_is_negotiated_per_session_and_port() {
    let mut wired = Wired::default();
    let start = u32::MAX - 24;
    for (port, device, payload) in [(One, 2, dygma_protocol::FAST_WIRED), (Two, 1, b"DFY2ms")] {
        wired.receive(port, start, packet(device, 1, &[])).unwrap();
        assert_eq!(wired.pop(port), Some(packet(5, 1, &[])));
        wired
            .receive(port, start, packet(device, 2, payload))
            .unwrap();
        wired
            .receive(port, start, packet(device, 10, &[1; 5]))
            .unwrap();
    }
    assert_eq!(wired.tick(24), [false, false]);
    assert_eq!(wired.matrix().rows(), [0x8001; 5]);
    assert_eq!(wired.tick(25), [true, false]);
    assert_eq!(wired.matrix().rows(), [1; 5]);
    connect(&mut wired, One, 2, 25);
    wired
        .receive(One, 25, packet(2, 2, dygma_protocol::FAST_WIRED))
        .unwrap();
    assert_eq!(wired.tick(974), [false, false]);
    assert_eq!(wired.tick(975), [false, true]);
    assert_eq!(wired.tick(1025), [true, false]);
}

#[test]
fn saving_mode_coalesces_per_peer_and_is_restored_on_reconnect() {
    let mut wired = Wired::default();
    wired.set_battery_saving(1);
    connect(&mut wired, One, 2, 0);
    connect(&mut wired, Two, 1, 0);
    wired.set_keyscan_interval(15);
    for port in [One, Two] {
        for command in [2, 51, 52, 11] {
            let reply = wired.pop(port).unwrap();
            assert_eq!(reply.command, command);
            assert!(reply.more);
        }
    }
    assert_eq!(wired.pop(One), Some(packet(5, 42, &[1])));
    wired.set_battery_saving(0);
    for port in [Two, One] {
        assert_eq!(wired.pop(port), Some(packet(5, 42, &[0])));
        assert_eq!(wired.pop(port), None);
    }
    wired.disconnect(Two);
    wired.set_battery_saving(1);
    assert_eq!(wired.pop(One), Some(packet(5, 42, &[1])));
    connect(&mut wired, Two, 1, 2);
    for command in [2, 51, 52, 42] {
        let packet = wired.pop(Two).unwrap();
        assert_eq!(packet.command, command);
        if command == 42 {
            assert_eq!(packet.payload, [1]);
        }
    }
    for command in [51, 52] {
        assert_eq!(wired.pop(One).unwrap().command, command);
    }
    wired.set_battery_saving(1);
    assert!(wired.pop(One).is_none() && wired.pop(Two).is_none());
}
