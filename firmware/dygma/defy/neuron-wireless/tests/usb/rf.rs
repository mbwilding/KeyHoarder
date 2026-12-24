mod lighting;
mod mixed;
mod scanners;
#[cfg(feature = "radio-trial")]
mod timed;
use super::{Events, session, typing::reports};
use crate::commands::{PARTIAL, QUERY, incoming, post, scalar};
use config_protocol::Request;
use dygma_neuron_wireless::connection::{
    link::State,
    rf::{PIPE_CAPACITY, Pair, Release},
};
use dygma_protocol::{
    Error, HAS_KEYS, MAX_RF_SIZE, Packet,
    Side::{self, Left, Right},
    rf::{self, Receive, Transmit},
};

const SIDES: [Side; 2] = [Left, Right];
const CTRL: &[u8] = &[0, 0, 0, 0, 1];
const P: &[u8] = &[0, 4, 0, 0, 0];
const UP: &[u8] = &[0; 5];

fn frame(side: Side, command: u8, rows: &[u8]) -> Vec<u8> {
    Packet {
        device: rf::side_device(side),
        command,
        more: false,
        payload: rows,
    }
    .write_rf(&mut [0; MAX_RF_SIZE])
    .unwrap()
    .to_vec()
}

fn turn(pair: &mut Pair, events: &Events, now: u64) -> [Option<u8>; 2] {
    pair.poll_usb(events, now).map(Result::unwrap)
}

fn gateway(pair: &mut Pair, side: Side, data: &[u8], expected: Option<u8>) {
    let (a, b) = data.split_at(data.len() / 2);
    let (rx, tx) = pair
        .pipe(side)
        .gateway([a, b], 64, MAX_RF_SIZE, |bytes| {
            let (packet, rest) = Packet::from_rf(bytes).unwrap();
            assert!(rest.is_empty());
            assert_eq!(
                packet,
                Packet {
                    device: 6,
                    command: expected.unwrap(),
                    more: false,
                    payload: match expected.unwrap() {
                        20 => &[128, 128, 0, 1],
                        42 => &[1],
                        51 => &[0],
                        52 => &[1, 0, 0, 0],
                        _ => &[],
                    }
                }
            );
        })
        .unwrap();
    assert_eq!(
        tx,
        if expected.is_some() {
            Transmit::Submitted(())
        } else {
            Transmit::Idle
        }
    );
    assert_eq!(
        rx,
        if data.is_empty() {
            Receive::Incomplete
        } else {
            Receive::Accepted(data.len())
        }
    );
}

fn connect(pair: &mut Pair, events: &Events) {
    connect_with_mode(pair, events, 1);
}

fn connect_with_mode(pair: &mut Pair, events: &Events, mode: u8) {
    connect_at(pair, events, mode, 0);
}

fn connect_at(pair: &mut Pair, events: &Events, mode: u8, start: u64) {
    assert_eq!(pair.notify_host(Default::default(), true), [Ok(false); 2]);
    for side in SIDES {
        pair.pipe(side).set_online(true);
    }
    for i in 0..=5 {
        for side in SIDES {
            let reply = if i == 5 {
                frame(side, 2, &[])
            } else {
                Vec::new()
            };
            gateway(pair, side, &reply, matches!(i, 2 | 5).then_some(1));
        }
        assert_eq!(
            turn(pair, events, start + i),
            [if i == 5 { Some(2) } else { None }; 2]
        );
    }
    for side in SIDES {
        assert_eq!(pair.pipe(side).state(), State::Connected);
        gateway(pair, side, &[], Some(2));
        for index in 0..if side == Left { 2 } else { 1 } {
            gateway(pair, side, &[], Some(51));
            gateway(pair, side, &[], Some(52));
            gateway(pair, side, &[], Some(20));
            if index == 0 {
                setting(pair, side, 42, mode, false);
            }
        }
    }
}

#[test]
fn usb_configurator_edits_the_live_map_and_watches_both_rf_halves() {
    use crate::commands::Sim;
    use config_client::Client;
    use config_protocol::{Event, Response, Table};
    use std::time::Duration;

    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        let mut client = Client::new(Sim {
            io,
            poll: &mut *poll,
        });
        let len = client.describe().unwrap().table_len(Table::Keys);
        let mut keys = client.read_table(Table::Keys, len).unwrap();
        let pos = 2 * (16 + 13);
        assert_eq!(&keys[pos..pos + 2], &19u16.to_le_bytes());
        keys[pos..pos + 2].copy_from_slice(&20u16.to_le_bytes());
        client.write_table(Table::Keys, &keys).unwrap();
        client
            .call(&Request::WatchKeys { on: true }, |r| {
                (r == Response::Done).then_some(())
            })
            .unwrap();
        for (now, left, right) in [(6, CTRL, P), (7, CTRL, UP), (8, UP, UP)] {
            for (side, rows) in [(Left, left), (Right, right)] {
                gateway(&mut pair, side, &frame(side, HAS_KEYS, rows), None);
            }
            assert_eq!(turn(&mut pair, events, now), [Some(HAS_KEYS); 2]);
            assert_eq!(client.read_table(Table::Keys, len).unwrap(), keys);
            client.listen(Duration::ZERO).unwrap();
            let mut held = [0; 16];
            if left == CTRL {
                held[8] = 1;
            }
            if right == P {
                held[3] = 1 << 5;
            }
            assert_eq!(client.events.last(), Some(&Event::Keys(held)));
        }
        drop(client);
        reports(io, poll, &[(1, 0), (1, 16), (1, 0), (0, 0)]);
    });
}

#[test]
fn simultaneous_rf_chord_and_both_disconnect_orders_drain_through_blocked_usb() {
    for first in SIDES {
        session(|io, events, poll| {
            let mut pair = Pair::default();
            connect(&mut pair, events);
            io.limit_in(0x81, 0);
            for (side, rows) in [(Left, CTRL), (Right, P)] {
                gateway(&mut pair, side, &frame(side, HAS_KEYS, rows), None);
            }
            assert_eq!(turn(&mut pair, events, 6), [Some(HAS_KEYS); 2]);
            poll();
            let second = if first == Left { Right } else { Left };
            for (now, side) in [(7, first), (9, second)] {
                pair.pipe(side).set_online(false);
                assert_eq!(turn(&mut pair, events, now), [None; 2]);
                let released = turn(&mut pair, events, now + 1);
                assert_eq!(released[usize::from(side == Right)], Some(3));
                poll();
            }
            assert_eq!(io.recv(0x81), None);
            io.limit_in(0x81, 4);
            let remaining = if first == Left { (0, 8) } else { (1, 0) };
            reports(io, poll, &[(1, 0), (1, 8), remaining, (0, 0)]);
        });
    }
}

#[test]
fn malformed_and_misdirected_rf_packets_do_not_hide_the_other_hands_release() {
    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        gateway(&mut pair, Left, &frame(Left, HAS_KEYS, CTRL), None);
        gateway(&mut pair, Right, &frame(Right, HAS_KEYS, P), None);
        turn(&mut pair, events, 6);
        reports(io, poll, &[(1, 0), (1, 8)]);
        gateway(&mut pair, Left, &frame(Left, HAS_KEYS, &[0; 4]), None);
        gateway(&mut pair, Right, &frame(Right, HAS_KEYS, UP), None);
        assert_eq!(
            pair.poll_usb(events, 7),
            [Err(Error::InvalidLength), Ok(Some(HAS_KEYS))]
        );
        reports(io, poll, &[(1, 0)]);
        gateway(&mut pair, Left, &frame(Right, HAS_KEYS, P), None);
        for t in 8..10 {
            assert_eq!(turn(&mut pair, events, t), [None; 2]);
        }
        reports(io, poll, &[]);
        assert_eq!(turn(&mut pair, events, 10), [Some(3), None]);
        reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn fallback_releases_only_the_missing_hand_when_the_new_probe_loses_its_ack() {
    for release in [Release::Stock, Release::OnDetach, Release::LatchedLoss] {
        for lost in SIDES {
            for cut in 7..=10 {
                session(|io, events, poll| {
                    let mut pair = Pair::new(release);
                    connect(&mut pair, events);
                    gateway(&mut pair, Left, &frame(Left, HAS_KEYS, CTRL), None);
                    gateway(&mut pair, Right, &frame(Right, HAS_KEYS, P), None);
                    turn(&mut pair, events, 6);
                    reports(io, poll, &[(1, 0), (1, 8)]);
                    for now in 7..=12 {
                        if now == cut {
                            pair.pipe(lost).set_online(false);
                        }
                        if now < cut {
                            match now {
                                7 => gateway(&mut pair, lost, &frame(lost, 1, &[]), None),
                                9 => gateway(&mut pair, lost, &frame(lost, 2, &[]), Some(1)),
                                _ => (),
                            }
                        }
                        turn(&mut pair, events, now);
                    }
                    assert_eq!(pair.pipe(lost).state(), State::Detached);
                    let remaining = if lost == Left { (0, 8) } else { (1, 0) };
                    if release == Release::Stock && matches!(cut, 8 | 9) {
                        reports(io, poll, &[]);
                    } else {
                        reports(io, poll, &[remaining]);
                    }
                    let other = if lost == Left { Right } else { Left };
                    if cut == 10 {
                        gateway(&mut pair, other, &[], Some(51));
                        gateway(&mut pair, other, &[], Some(52));
                        gateway(&mut pair, other, &[], Some(20));
                    }
                    if matches!(cut, 7 | 10) {
                        gateway(&mut pair, other, &[], Some(20));
                    }
                    gateway(&mut pair, other, &frame(other, HAS_KEYS, UP), None);
                    turn(&mut pair, events, 13);
                    let held = if lost == Left { (1, 0) } else { (0, 8) };
                    reports(
                        io,
                        poll,
                        &[if release == Release::Stock && matches!(cut, 8 | 9) {
                            held
                        } else {
                            (0, 0)
                        }],
                    );
                });
            }
        }
    }
}

#[test]
fn a_brief_loss_between_dispatches_requires_a_fresh_handshake_only_when_latched() {
    for release in [Release::Stock, Release::OnDetach, Release::LatchedLoss] {
        for lost in SIDES {
            for outages in [1, 3] {
                session(|io, events, poll| {
                    let mut pair = Pair::new(release);
                    connect(&mut pair, events);
                    gateway(&mut pair, Left, &frame(Left, HAS_KEYS, CTRL), None);
                    gateway(&mut pair, Right, &frame(Right, HAS_KEYS, P), None);
                    turn(&mut pair, events, 6);
                    reports(io, poll, &[(1, 0), (1, 8)]);
                    io.limit_in(0x81, 0);
                    for _ in 0..outages {
                        pair.pipe(lost).set_online(false);
                        pair.pipe(lost).set_online(true);
                    }
                    let held = if lost == Left { CTRL } else { P };
                    gateway(&mut pair, lost, &frame(lost, HAS_KEYS, held), None);
                    for now in 7..=9 {
                        turn(&mut pair, events, now);
                        poll();
                    }
                    if release == Release::LatchedLoss {
                        assert_eq!(pair.pipe(lost).state(), State::Detached);
                        turn(&mut pair, events, 10);
                        turn(&mut pair, events, 11);
                        gateway(&mut pair, lost, &frame(lost, 2, &[]), Some(1));
                        turn(&mut pair, events, 12);
                        gateway(&mut pair, lost, &frame(lost, HAS_KEYS, held), Some(2));
                        turn(&mut pair, events, 13);
                    }
                    assert_eq!(pair.pipe(lost).state(), State::Connected);
                    assert_eq!(io.recv(0x81), None);
                    io.limit_in(0x81, 4);
                    if release == Release::LatchedLoss {
                        let remaining = if lost == Left { (0, 8) } else { (1, 0) };
                        reports(io, poll, &[remaining, (1, 8)]);
                    } else {
                        reports(io, poll, &[]);
                    }
                });
            }
        }
    }
}

#[test]
fn a_full_pipe_does_not_suppress_the_other_sides_configuration_or_host_status() {
    for blocked in SIDES {
        for space in 0..=3 {
            session(|_, events, _| {
                let mut pair = Pair::default();
                connect(&mut pair, events);
                let other = if blocked == Left { Right } else { Left };
                let filler = Packet {
                    command: 6,
                    device: rf::side_device(blocked),
                    more: false,
                    payload: &[],
                };
                let count = PIPE_CAPACITY - space;
                for _ in 0..count {
                    assert_eq!(pair.send(filler), SIDES.map(|s| Ok(s == blocked)));
                }
                gateway(&mut pair, other, &frame(other, 2, &[]), None);
                turn(&mut pair, events, 6);
                for _ in 0..count {
                    gateway(&mut pair, blocked, &[], Some(6));
                }
                for command in [51, 52, 20].into_iter().take(space) {
                    gateway(&mut pair, blocked, &[], Some(command));
                }
                gateway(&mut pair, blocked, &[], None);
                for command in [51, 52, 20, 42] {
                    gateway(&mut pair, other, &[], Some(command));
                }
                gateway(&mut pair, other, &[], None);
            });
        }
    }
}

#[test]
fn requests_from_both_halves_are_seen_after_dispatch_and_share_one_status_broadcast() {
    use dygma_neuron_wireless::connection::{Selector, Signals};
    session(|_, events, _| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        let mut selector = Selector::new(false);
        let signals = Signals {
            rf_started: true,
            usb_ready: true,
            ..Signals::default()
        };
        for now in [0, 1, 250_000] {
            assert!(
                pair.step(events, &mut selector, now, signals)
                    .notified
                    .is_none()
            );
        }
        let sent = Some([Ok(true); 2]);
        assert_eq!(
            pair.step(events, &mut selector, 250_001, signals).notified,
            sent
        );
        for side in SIDES {
            gateway(&mut pair, side, &frame(side, 53, &[]), Some(52));
        }
        let requested = pair.step(events, &mut selector, 250_002, signals);
        assert_eq!(requested.callbacks, [Ok(Some(53)); 2]);
        assert_eq!(requested.notified, None);
        for side in SIDES {
            gateway(&mut pair, side, &frame(side, 21, &[]), None);
        }
        assert_eq!(
            pair.step(events, &mut selector, 499_999, signals).callbacks,
            [Ok(Some(21)); 2]
        );
        let ready = pair.step(events, &mut selector, 500_000, signals);
        assert_eq!(ready.effects.refresh_mode, 1);
        assert_eq!(ready.notified, None);
        assert_eq!(
            pair.step(events, &mut selector, 500_001, signals).notified,
            sent
        );
        for side in SIDES {
            gateway(&mut pair, side, &[], Some(52));
            gateway(&mut pair, side, &[], None);
        }
        for now in [500_002, 750_000, 750_001] {
            assert_eq!(
                pair.step(events, &mut selector, now, signals).notified,
                None
            );
        }
    });
}

#[test]
fn configuration_sees_rf_identity_samples_and_independent_disconnect_grace() {
    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        let mut query = |line| super::request(io, poll, line);
        assert_eq!(query("hardware.sideLeft\n"), b"3 ");
        assert_eq!(query("hardware.sideRight\n"), b"4 ");
        gateway(&mut pair, Left, &frame(Left, 40, &[63, 1, 2]), None);
        gateway(&mut pair, Right, &frame(Right, 40, &[76]), None);
        assert_eq!(turn(&mut pair, events, 10), [Some(40); 2]);
        assert_eq!(query("wireless.battery.left.level\n"), b"63 ");
        assert_eq!(query("wireless.battery.right.level\n"), b"76 ");
        for i in 0..5 {
            for side in SIDES {
                gateway(&mut pair, side, &frame(side, 41, &[1]), None);
            }
            assert_eq!(turn(&mut pair, events, 20 + i), [Some(41); 2]);
            if i == 3 {
                assert_eq!(query("wireless.battery.left.status\n"), b"4 ");
                assert_eq!(query("wireless.battery.right.status\n"), b"1 ");
            }
        }
        pair.pipe(Left).set_online(false);
        turn(&mut pair, events, 900);
        assert_eq!(turn(&mut pair, events, 1000), [Some(3), None]);
        assert_eq!(query("hardware.sideLeft\n"), b"0 ");
        assert_eq!(query("hardware.sideRight\n"), b"4 ");
        assert_eq!(query("wireless.battery.left.level\n"), b"");
        turn(&mut pair, events, 3_000_999);
        gateway(&mut pair, Right, &[], Some(20));
        gateway(&mut pair, Right, &[], None);
        assert_eq!(query("wireless.battery.left.status\n"), b"1 ");
        turn(&mut pair, events, 3_001_000);
        assert_eq!(query("wireless.battery.left.status\n"), b"4 ");
        assert_eq!(query("wireless.battery.right.status\n"), b"1 ");
        assert_eq!(query("wireless.battery.right.level\n"), b"76 ");
    });
}

#[test]
fn blocked_refresh_reply_still_starts_the_refresh() {
    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        assert_eq!(
            super::request(io, poll, "wireless.battery.right.status\n"),
            b"4 "
        );
        turn(&mut pair, events, 1_500_000);
        for side in SIDES {
            gateway(&mut pair, side, &[], None);
        }
        io.limit_in(0x82, 0);
        post(io, QUERY, &Request::RefreshBattery { right: false });
        poll();
        turn(&mut pair, events, 2_999_999);
        for side in SIDES {
            gateway(&mut pair, side, &[], None);
        }
        turn(&mut pair, events, 3_000_000);
        for side in SIDES {
            gateway(&mut pair, side, &[], Some(41));
        }
        for i in 0..5 {
            gateway(&mut pair, Left, &frame(Left, 41, &[2]), None);
            turn(&mut pair, events, 3_001_000 + i);
        }
        io.limit_in(0x82, 10);
        poll();
        assert_eq!(incoming(io).replies, [QUERY]);
        assert_eq!(
            super::request(io, poll, "wireless.battery.left.status\n"),
            b"2 "
        );
        gateway(&mut pair, Left, &frame(Left, 41, &[1]), None);
        turn(&mut pair, events, 4_501_000);
        for side in SIDES {
            gateway(&mut pair, side, &[], Some(41));
            gateway(&mut pair, side, &[], None);
        }
    });
}

fn setting(pair: &mut Pair, side: Side, command: u8, value: u8, more: bool) {
    outgoing(pair, side, command, &[value], more);
}

fn outgoing(pair: &mut Pair, side: Side, command: u8, payload: &[u8], more: bool) {
    let (_, tx) = pair
        .pipe(side)
        .gateway([&[], &[]], 64, MAX_RF_SIZE, |bytes| {
            let (packet, rest) = Packet::from_rf(bytes).unwrap();
            assert!(rest.is_empty());
            assert_eq!(
                packet,
                Packet {
                    device: 6,
                    command,
                    more,
                    payload,
                }
            );
        })
        .unwrap();
    assert_eq!(tx, Transmit::Submitted(()));
}

#[test]
fn edits_broadcast_in_order_and_only_the_reconnecting_hand_gets_its_mode() {
    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        for value in [1, 1, 255] {
            assert!(
                super::request(io, poll, &format!("hardware.keyscanInterval {value}\n")).is_empty()
            );
            assert!(
                super::request(io, poll, &format!("power.battery_saving_mode {value}\n"))
                    .is_empty()
            );
        }
        assert_eq!(
            super::request(io, poll, "power.battery_saving_mode\n"),
            b"255 "
        );
        turn(&mut pair, events, 6);
        for side in SIDES {
            for mode in [1, 1, 255] {
                setting(&mut pair, side, 11, mode, false);
                setting(&mut pair, side, 42, mode, false);
            }
            gateway(&mut pair, side, &[], None);
        }
        for (i, side) in SIDES.into_iter().enumerate() {
            let mut bytes = [0; MAX_RF_SIZE];
            let hello = Packet {
                command: 2,
                device: rf::side_device(side),
                more: true,
                payload: &[],
            }
            .write_rf(&mut bytes)
            .unwrap();
            gateway(&mut pair, side, hello, None);
            turn(&mut pair, events, 7 + i as u64);
            for target in SIDES {
                gateway(&mut pair, target, &[], Some(51));
                gateway(&mut pair, target, &[], Some(52));
                gateway(&mut pair, target, &[], Some(20));
                if side == target {
                    setting(&mut pair, target, 42, 255, true);
                }
                gateway(&mut pair, target, &[], None);
            }
        }
    });
}

#[test]
fn reporting_runs_before_rf_samples_at_the_refresh_deadline_including_wrap() {
    for start in [1000, u64::from(u32::MAX) - 1499] {
        for elapsed in [1499, 1500, 1501] {
            session(|io, events, poll| {
                let mut pair = Pair::default();
                connect(&mut pair, events);
                turn(&mut pair, events, start * 1000);
                assert_eq!(
                    super::request(io, poll, "wireless.battery.left.status\n"),
                    b"4 "
                );
                for side in SIDES {
                    gateway(&mut pair, side, &frame(side, 41, &[2]), None);
                }
                assert_eq!(
                    turn(&mut pair, events, (start + elapsed) * 1000),
                    [Some(41); 2]
                );
                turn(&mut pair, events, (start + 3100) * 1000);
                for side in SIDES {
                    gateway(&mut pair, side, &[], (elapsed >= 1500).then_some(41));
                    gateway(&mut pair, side, &[], None);
                }
            });
        }
    }
}

#[test]
fn expired_disconnect_is_visible_to_connector_selection_in_the_same_cycle() {
    use dygma_neuron_wireless::connection::{Phase, Selector, Signals};
    for lost in SIDES {
        for elapsed in [2999, 3000] {
            session(|_, events, _| {
                let mut pair = Pair::default();
                connect(&mut pair, events);
                for i in 0..5 {
                    gateway(&mut pair, lost, &frame(lost, 41, &[2]), None);
                    turn(&mut pair, events, i + 6);
                }
                pair.pipe(lost).set_online(false);
                turn(&mut pair, events, 999);
                turn(&mut pair, events, 1000);
                let signals = Signals {
                    wireless_board: true,
                    connectors: [true, false],
                    ..Default::default()
                };
                let mut selector = Selector::new(false);
                let deadline = (elapsed + 1) * 1000;
                for i in 0..5 {
                    pair.step(events, &mut selector, deadline - 5 + i, signals);
                }
                assert_eq!(selector.phase(), Phase::Connectors);
                pair.step(events, &mut selector, deadline, signals);
                assert_eq!(
                    selector.phase(),
                    if elapsed == 2999 {
                        Phase::Pairing
                    } else {
                        Phase::InitialiseBle
                    }
                );
            });
        }
    }
}

#[test]
fn active_rf_uses_battery_levels_even_before_socket_signals_settle() {
    for connectors in [[true, true], [true, false], [false, true], [false, false]] {
        session(|io, events, poll| {
            let mut pair = Pair::new(Release::LatchedLoss);
            connect(&mut pair, events);
            let signals = dygma_neuron_wireless::connection::Signals {
                connectors,
                ..Default::default()
            };
            assert_eq!(pair.notify_host(signals, true), [Ok(true); 2]);
            super::request(io, poll, "lighting.wireless.underglow_brightness 0\n");
            turn(&mut pair, events, 6);
            for side in SIDES {
                outgoing(&mut pair, side, 52, &signals.host_status(true), false);
                outgoing(&mut pair, side, 20, &[128, 0, 0, 1], false);
            }
        });
    }
}

#[test]
fn blocked_brightness_edits_select_the_pair_at_each_write_and_reach_the_survivor() {
    use dygma_neuron_wireless::connection::{Ble, Signals};
    for bits in 0..8 {
        session(|io, events, poll| {
            let mut pair = Pair::default();
            connect(&mut pair, events);
            let signals = Signals {
                connectors: [bits & 1 != 0, bits & 2 != 0],
                ble: if bits & 4 != 0 {
                    Ble::Initialised
                } else {
                    Ble::Off
                },
                ..Signals::default()
            };
            assert_eq!(pair.notify_host(signals, true), [Ok(true); 2]);
            for side in SIDES {
                outgoing(&mut pair, side, 52, &signals.host_status(true), false);
            }
            for line in [
                "lighting.wired.key_brightness 187\n",
                "lighting.wired.underglow_brightness 48\n",
                "lighting.wireless.key_brightness 82\n",
            ] {
                assert!(super::request(io, poll, line).is_empty());
            }
            io.limit_in(0x82, 0);
            for (id, name, value) in [
                (QUERY, "lighting.wireless.underglow_brightness", 29),
                (PARTIAL, "lighting.wired.key_brightness", 99),
            ] {
                let index = scalar(name).unwrap();
                post(io, id, &Request::WriteScalar { index, value });
            }
            poll();
            turn(&mut pair, events, 6);
            let levels = if bits == 3 {
                [[187, 255], [187, 48], [187, 48], [187, 48]]
            } else {
                [[128, 128], [128, 128], [82, 128], [82, 29]]
            };
            for side in SIDES {
                for [keys, glow] in levels {
                    outgoing(&mut pair, side, 20, &[keys, glow, 0, 1], false);
                }
                gateway(&mut pair, side, &[], None);
            }
            pair.pipe(Left).set_online(false);
            turn(&mut pair, events, 7);
            turn(&mut pair, events, 8);
            let [keys, glow] = levels[3];
            outgoing(&mut pair, Right, 20, &[keys, glow, 0, 1], false);
            gateway(&mut pair, Right, &[], None);
            assert_eq!(io.recv(0x82), None);
        });
    }
}

#[test]
fn queued_battery_samples_delay_only_their_own_hands_release() {
    for batch in [1usize, 2, 4, 8, 16, 32] {
        let last = 11 + PIPE_CAPACITY.div_ceil(batch.min(16));
        for blocked in SIDES {
            session(|io, events, poll| {
                let mut pair = Pair::default();
                connect(&mut pair, events);
                for (side, rows) in [(Left, CTRL), (Right, P)] {
                    gateway(&mut pair, side, &frame(side, HAS_KEYS, rows), None);
                }
                turn(&mut pair, events, 6);
                reports(io, poll, &[(1, 0), (1, 8)]);
                for _ in 0..PIPE_CAPACITY {
                    gateway(&mut pair, blocked, &frame(blocked, 40, &[75]), None);
                }
                let mut bursts = SIDES.map(|side| {
                    let held = if side == Left { CTRL } else { P };
                    (0..11)
                        .flat_map(|i| frame(side, HAS_KEYS, if i == 10 { UP } else { held }))
                        .collect::<Vec<_>>()
                });
                let mut expected = [0; 2];
                let mut drained = 0;
                io.limit_in(0x81, 0);
                for t in 0..PIPE_CAPACITY + 11 {
                    for (side, bytes) in SIDES.into_iter().zip(&mut bursts) {
                        let split = bytes.len().min(3);
                        let (rx, tx) = pair
                            .pipe(side)
                            .gateway(
                                [&bytes[..split], &bytes[split..]],
                                127,
                                MAX_RF_SIZE,
                                |_| panic!(),
                            )
                            .unwrap();
                        assert_eq!(tx, Transmit::Idle);
                        assert_eq!(
                            rx,
                            if side == blocked && t == 0 {
                                Receive::Blocked
                            } else if bytes.is_empty() {
                                Receive::Incomplete
                            } else {
                                Receive::Accepted(11)
                            }
                        );
                        bytes.drain(..rx.consumed());
                    }
                    let callbacks = turn(&mut pair, events, 7 + t as u64);
                    let extra = pair.drain_telemetry(events, batch - 1);
                    assert_eq!(extra[usize::from(blocked == Left)], 0);
                    drained += extra.iter().sum::<usize>();
                    for (i, side) in SIDES.into_iter().enumerate() {
                        let prior =
                            usize::from(side == blocked) * PIPE_CAPACITY.div_ceil(batch.min(16));
                        let command = if t < prior {
                            Some(40)
                        } else if t < prior + 11 {
                            Some(HAS_KEYS)
                        } else {
                            None
                        };
                        assert_eq!(callbacks[i], command);
                        if command == Some(HAS_KEYS) {
                            expected[i] = t + 1;
                        }
                    }
                    poll();
                }
                assert!(bursts.iter().all(Vec::is_empty));
                assert_eq!(drained + last - 11, PIPE_CAPACITY);
                assert_eq!(
                    expected,
                    SIDES.map(|s| if s == blocked { last } else { 11 })
                );
                assert_eq!(io.recv(0x81), None);
                io.limit_in(0x81, 2);
                let remaining = if blocked == Left { (1, 0) } else { (0, 8) };
                reports(io, poll, &[remaining, (0, 0)]);
            });
        }
    }
}

#[test]
fn telemetry_batches_preserve_the_filter_and_stop_at_keys_errors_and_loss() {
    session(|io, events, poll| {
        let mut pair = Pair::new(Release::LatchedLoss);
        connect(&mut pair, events);
        for side in SIDES {
            for _ in 0..5 {
                gateway(&mut pair, side, &frame(side, 41, &[1]), None);
            }
            gateway(&mut pair, side, &frame(side, HAS_KEYS, UP), None);
            gateway(&mut pair, side, &frame(side, 40, &[52, 0, 0]), None);
            gateway(&mut pair, side, &frame(side, 41, &[]), None);
            gateway(&mut pair, side, &frame(side, 40, &[67]), None);
        }
        assert_eq!(turn(&mut pair, events, 6), [Some(41); 2]);
        assert_eq!(pair.drain_telemetry(events, 3), [3; 2]);
        assert_eq!(
            super::request(io, poll, "wireless.battery.left.status\n"),
            b"4 "
        );
        assert_eq!(
            super::request(io, poll, "wireless.battery.right.status\n"),
            b"1 "
        );
        assert_eq!(pair.drain_telemetry(events, 15), [1; 2]);
        assert_eq!(
            super::request(io, poll, "wireless.battery.left.status\n"),
            b"1 "
        );
        assert_eq!(turn(&mut pair, events, 7), [Some(HAS_KEYS); 2]);
        assert_eq!(pair.drain_telemetry(events, 15), [1; 2]);
        assert_eq!(
            super::request(io, poll, "wireless.battery.left.level\n"),
            b"52 "
        );
        assert_eq!(pair.poll_usb(events, 8), [Err(Error::InvalidLength); 2]);
        pair.pipe(Left).set_online(false);
        pair.pipe(Left).set_online(true);
        gateway(&mut pair, Left, &frame(Left, 40, &[11]), None);
        assert_eq!(pair.drain_telemetry(events, 15), [0, 1]);
        assert_eq!(
            super::request(io, poll, "wireless.battery.left.level\n"),
            b"52 "
        );
        assert_eq!(
            super::request(io, poll, "wireless.battery.right.level\n"),
            b"67 "
        );
        gateway(&mut pair, Right, &frame(Left, 40, &[21]), None);
        gateway(&mut pair, Right, &frame(Right, 40, &[22]), None);
        assert_eq!(pair.drain_telemetry(events, 15), [0; 2]);
        assert_eq!(turn(&mut pair, events, 9), [None; 2]);
        assert_eq!(pair.drain_telemetry(events, 15), [0; 2]);
    });
}

#[test]
fn radio_retries_rejected_writes_without_replaying_received_keys() {
    #[derive(Default)]
    struct Radio {
        blocked: bool,
        bytes: Vec<u8>,
        writes: Vec<Vec<u8>>,
    }

    impl rf::Radio for Radio {
        type Error = ();

        fn read(&mut self, side: Side, buffer: &mut [u8]) -> Result<usize, ()> {
            assert_eq!(side, Right);
            let n = buffer.len().min(self.bytes.len());
            buffer[..n].copy_from_slice(&self.bytes[..n]);
            self.bytes.drain(..n);
            Ok(n)
        }

        fn free(&mut self, _: Side) -> Result<usize, ()> {
            Ok(if self.blocked { 0 } else { MAX_RF_SIZE })
        }

        fn send(&mut self, side: Side, frame: &[u8]) -> Result<(), ()> {
            assert_eq!(side, Right);
            self.writes.push(frame.to_vec());
            if self.writes.len() == 1 {
                Err(())
            } else {
                Ok(())
            }
        }
    }

    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        let mut radio = Radio::default();
        let press = frame(Right, HAS_KEYS, P);
        let release = frame(Right, HAS_KEYS, UP);
        radio.bytes.extend_from_slice(&press[..4]);
        assert_eq!(
            pair.pipe(Right).service(&mut radio),
            Ok(Some((Receive::Incomplete, Transmit::Idle)))
        );
        assert_eq!(
            pair.send(Packet {
                command: 42,
                device: rf::side_device(Right),
                more: false,
                payload: &[1]
            }),
            [Ok(false), Ok(true)]
        );
        radio.bytes.extend_from_slice(&press[4..]);
        radio.bytes.extend_from_slice(&release);
        assert_eq!(pair.pipe(Right).service(&mut radio), Err(()));
        assert_eq!(turn(&mut pair, events, 6), [None, Some(HAS_KEYS)]);
        poll();
        assert_eq!(
            pair.pipe(Right).service(&mut radio),
            Ok(Some((
                Receive::Accepted(release.len()),
                Transmit::Submitted(())
            )))
        );
        assert_eq!(radio.writes.len(), 2);
        assert_eq!(radio.writes[0], radio.writes[1]);
        assert_eq!(turn(&mut pair, events, 7), [None, Some(HAS_KEYS)]);
        poll();
        assert_eq!(turn(&mut pair, events, 8), [None, None]);
        reports(io, poll, &[(0, 8), (0, 0)]);
        assert_eq!(
            pair.send(Packet {
                command: 42,
                device: rf::side_device(Right),
                more: false,
                payload: &[1]
            }),
            [Ok(false), Ok(true)]
        );
        let pipe = pair.pipe(Right);
        radio.bytes.extend_from_slice(&press[..4]);
        radio.blocked = true;
        assert_eq!(pipe.flush(&mut radio), Ok(Transmit::Blocked));
        radio.blocked = false;
        assert_eq!(pipe.flush(&mut radio), Ok(Transmit::Submitted(())));
        assert_eq!(pipe.flush(&mut radio), Ok(Transmit::Idle));
        assert_eq!(radio.writes.len(), 3);
        assert_eq!(radio.writes[1], radio.writes[2]);
        assert_eq!(radio.bytes, &press[..4]);
        assert_eq!(
            pipe.service(&mut radio).unwrap().unwrap().0,
            Receive::Incomplete
        );
        pipe.set_online(false);
        assert_eq!(pipe.service(&mut radio), Ok(None));
        pipe.set_online(true);
        radio.bytes.extend_from_slice(&release);
        assert_eq!(
            pipe.service(&mut radio).unwrap().unwrap().0,
            Receive::Accepted(release.len())
        );
    });
}

#[test]
fn unavailable_rf_level_clears_one_hid_reading_until_the_next_sample() {
    session(|io, events, poll| {
        let mut pair = Pair::default();
        connect(&mut pair, events);
        gateway(&mut pair, Left, &frame(Left, 40, &[63]), None);
        gateway(&mut pair, Right, &frame(Right, 40, &[76]), None);
        assert_eq!(turn(&mut pair, events, 10), [Some(40); 2]);
        for (now, value, expected) in [
            (20, dygma_protocol::BATTERY_UNAVAILABLE, &b""[..]),
            (30, 63, b"63 "),
        ] {
            gateway(&mut pair, Left, &frame(Left, 40, &[value]), None);
            assert_eq!(turn(&mut pair, events, now)[0], Some(40));
            assert_eq!(
                super::request(io, poll, "wireless.battery.left.level\n"),
                expected
            );
            assert_eq!(
                super::request(io, poll, "wireless.battery.right.level\n"),
                b"76 "
            );
            assert_eq!(super::request(io, poll, "hardware.sideLeft\n"), b"3 ");
        }
    });
}
