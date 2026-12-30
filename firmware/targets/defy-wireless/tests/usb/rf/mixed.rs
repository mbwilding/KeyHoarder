use super::*;
use crate::{request, typing};
use dygma_neuron_wireless::bridge::Bridge;
use dygma_split_link::wired::Port;

#[cfg(feature = "half-recovery")]
#[test]
fn radio_rows_cannot_confirm_a_loader_request_during_handover() {
    use dygma_connection::hands::Hands;
    use keyboard_settings::boot_key::KeyStatus;

    session(|_, events, _| {
        let bridge = Bridge::new(events);
        bridge.tick(0, [true; 2]);
        let mut hands = Hands::default();
        for (i, port) in [Port::Two, Port::One].into_iter().enumerate() {
            typing::connect(&bridge, port, 1);
            hands.connected(3 + i as u8, false);
            hands.rows[i][0] = 1;
        }
        let keys = [&events.boot_key, &events.maintenance.alternate_key];
        for key in keys {
            assert!(key.arm(2));
        }
        let merged = events.inputs.borrow_mut().radio(&hands, [true; 2]);
        assert_eq!(merged[0], 0x8001);
        bridge.tick(3, [true; 2]);
        for key in keys {
            assert_eq!(key.status(3), KeyStatus::Waiting);
        }
        for (port, key) in [Port::Two, Port::One].into_iter().zip(keys) {
            typing::send(&bridge, port, 4, HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
            assert!(key.confirm(4));
        }
        assert_eq!(events.inputs.borrow_mut().radio(&hands, [false; 2])[0], 0);
    });
}

#[test]
fn cable_and_rf_hold_a_chord_across_status_polls_and_both_release_orders() {
    for cable in SIDES {
        let (port, radio, wired_key, radio_key, ids) = if cable == Left {
            (Port::Two, Right, CTRL, P, ["1 ", "4 "])
        } else {
            (Port::One, Left, P, CTRL, ["3 ", "2 "])
        };
        for cable_first in [true, false] {
            session(|io, events, poll| {
                let mut pair = Pair::default();
                connect(&mut pair, events);
                pair.pipe(cable).set_online(false);
                turn(&mut pair, events, 6);
                turn(&mut pair, events, 7);
                gateway(&mut pair, radio, &[], Some(20));
                let bridge = Bridge::new(events);
                let pins = [port == Port::One, port == Port::Two];
                bridge.tick(1, pins);
                typing::connect(&bridge, port, 1);
                let wired_report = if cable == Left { (1, 0) } else { (0, 8) };
                let radio_report = if cable == Left { (0, 8) } else { (1, 0) };
                typing::send(&bridge, port, 2, HAS_KEYS, &[wired_key]);
                reports(io, poll, &[wired_report]);
                gateway(&mut pair, radio, &frame(radio, HAS_KEYS, radio_key), None);
                turn(&mut pair, events, 3000);
                reports(io, poll, &[(1, 8)]);
                for t in 4..10 {
                    bridge.tick(t, pins);
                    turn(&mut pair, events, u64::from(t) * 1000);
                    for (line, id) in ["hardware.sideLeft\n", "hardware.sideRight\n"]
                        .into_iter()
                        .zip(ids)
                    {
                        assert_eq!(request(io, poll, line), id.as_bytes());
                    }
                    reports(io, poll, &[]);
                }
                for wired in [cable_first, !cable_first] {
                    if wired {
                        typing::send(&bridge, port, 10, HAS_KEYS, &[UP]);
                    } else {
                        gateway(&mut pair, radio, &frame(radio, HAS_KEYS, UP), None);
                        turn(&mut pair, events, 10000);
                    }
                    let report = if wired != cable_first {
                        (0, 0)
                    } else if wired {
                        radio_report
                    } else {
                        wired_report
                    };
                    reports(io, poll, &[report]);
                }
            });
        }
    }
}

#[test]
fn overlapping_links_keep_the_last_callback_even_for_identical_local_samples() {
    for (side, port, keys, held) in [
        (Left, Port::Two, CTRL, (1, 0)),
        (Right, Port::One, P, (0, 8)),
    ] {
        session(|io, events, poll| {
            let mut pair = Pair::default();
            connect(&mut pair, events);
            gateway(&mut pair, side, &frame(side, HAS_KEYS, keys), None);
            turn(&mut pair, events, 6);
            reports(io, poll, &[held]);
            let bridge = Bridge::new(events);
            bridge.tick(1, [port == Port::One, port == Port::Two]);
            typing::connect(&bridge, port, 1);
            reports(io, poll, &[]);
            let query = if side == Left {
                "hardware.sideLeft\n"
            } else {
                "hardware.sideRight\n"
            };
            assert_eq!(
                request(io, poll, query),
                if side == Left { b"1 " } else { b"2 " }
            );
            typing::send(&bridge, port, 2, HAS_KEYS, &[UP]);
            reports(io, poll, &[(0, 0)]);
            gateway(&mut pair, side, &frame(side, HAS_KEYS, keys), None);
            turn(&mut pair, events, 3000);
            reports(io, poll, &[held]);
            typing::send(&bridge, port, 4, HAS_KEYS, &[UP, keys]);
            reports(io, poll, &[(0, 0), held]);
            typing::send(&bridge, port, 5, 3, &[&[]]);
            assert_eq!(
                request(io, poll, query),
                if side == Left { b"3 " } else { b"4 " }
            );
            reports(io, poll, &[]);
            pair.pipe(side).set_online(false);
            turn(&mut pair, events, 6000);
            turn(&mut pair, events, 6001);
            reports(io, poll, &[(0, 0)]);
            assert_eq!(request(io, poll, query), b"0 ");
        });
    }
}

#[test]
fn losing_one_link_while_usb_is_down_rescans_only_the_survivor() {
    use crate::{Event, address_and_configure, released};
    for reset in [true, false] {
        for expire_cable in [true, false] {
            session(|io, events, poll| {
                let mut pair = Pair::default();
                connect(&mut pair, events);
                pair.pipe(Left).set_online(false);
                turn(&mut pair, events, 6);
                turn(&mut pair, events, 7);
                gateway(&mut pair, Right, &[], Some(20));
                let bridge = Bridge::new(events);
                let port = Port::Two;
                bridge.tick(1, [false, true]);
                typing::connect(&bridge, port, 1);
                typing::send(&bridge, port, 2, HAS_KEYS, &[CTRL]);
                gateway(&mut pair, Right, &frame(Right, HAS_KEYS, P), None);
                turn(&mut pair, events, 3000);
                reports(io, poll, &[(1, 0), (1, 8)]);
                io.event(if reset { Event::Reset } else { Event::Suspend });
                poll();
                if expire_cable {
                    bridge.tick(1002, [false, false]);
                    assert_eq!(bridge.connected(port), None);
                } else {
                    pair.pipe(Right).set_online(false);
                    turn(&mut pair, events, 4000);
                    turn(&mut pair, events, 4001);
                }
                poll();
                if reset {
                    address_and_configure(io, poll);
                } else {
                    io.event(Event::Resume);
                    poll();
                    released(io);
                }
                if expire_cable {
                    bridge.tick(1003, [false, false]);
                    reports(io, poll, &[(0, 8)]);
                    gateway(&mut pair, Right, &frame(Right, HAS_KEYS, UP), None);
                    turn(&mut pair, events, 1_004_000);
                } else {
                    turn(&mut pair, events, 5000);
                    reports(io, poll, &[(1, 0)]);
                    typing::send(&bridge, port, 6, HAS_KEYS, &[UP]);
                }
                reports(io, poll, &[(0, 0)]);
            });
        }
    }
}

#[test]
fn alternating_status_samples_share_one_filter_and_a_cable_sample_cancels_rf_refresh() {
    for (side, port, name, count) in [(Left, Port::Two, "left", 5), (Right, Port::One, "right", 4)]
    {
        session(|io, events, poll| {
            let mut pair = Pair::default();
            connect(&mut pair, events);
            let bridge = Bridge::new(events);
            bridge.tick(1, [port == Port::One, port == Port::Two]);
            typing::connect(&bridge, port, 1);
            let status = format!("wireless.battery.{name}.status\n");
            let level = format!("wireless.battery.{name}.level\n");
            for i in 0..count {
                let time = i + 2;
                if i % 2 == 0 {
                    typing::send(&bridge, port, time, 41, &[&[1]]);
                } else {
                    gateway(&mut pair, side, &frame(side, 41, &[1]), None);
                    turn(&mut pair, events, u64::from(time) * 1000);
                }
                assert_eq!(
                    request(io, poll, &status),
                    if i + 1 == count { b"1 " } else { b"4 " }
                );
            }
            typing::send(&bridge, port, 10, 41, &[&[2]]);
            typing::send(&bridge, port, 11, 40, &[&[37]]);
            assert_eq!(request(io, poll, &level), b"37 ");
            gateway(&mut pair, side, &frame(side, 40, &[72]), None);
            turn(&mut pair, events, 12000);
            assert_eq!(request(io, poll, &level), b"72 ");
            bridge.tick(1011, [false, false]);
            assert_eq!(request(io, poll, &level), b"");
            turn(&mut pair, events, 1_600_000);
            for hand in SIDES {
                gateway(&mut pair, hand, &[], None);
            }
            gateway(&mut pair, side, &frame(side, 40, &[63]), None);
            turn(&mut pair, events, 4_010_999);
            turn(&mut pair, events, 4_011_000);
            assert_eq!(request(io, poll, &level), b"63 ");
            assert_eq!(request(io, poll, &status), b"1 ");
        });
    }
}

#[test]
fn takeover_delivers_one_last_sample_and_can_leave_a_stale_reply_after_detach() {
    use dygma_neuron_wireless::connection::{Selector, Signals};
    for (side, port, keys, held) in [
        (Left, Port::Two, CTRL, (1, 0)),
        (Right, Port::One, P, (0, 8)),
    ] {
        for release in [Release::Stock, Release::OnDetach, Release::LatchedLoss] {
            for cut in 0..4 {
                session(|io, events, poll| {
                    let mut pair = Pair::new(release);
                    connect(&mut pair, events);
                    let mut selector = Selector::new(false);
                    let signals = Signals {
                        rf_started: true,
                        usb_ready: true,
                        ..Default::default()
                    };
                    let mut step = |pair: &mut Pair, t| {
                        pair.step(events, &mut selector, t, signals).callbacks
                            [usize::from(side == Right)]
                        .unwrap()
                    };
                    let bridge = Bridge::new(events);
                    bridge.tick(1, [port == Port::One, port == Port::Two]);
                    typing::connect(&bridge, port, 1);
                    gateway(&mut pair, side, &frame(side, HAS_KEYS, keys), None);
                    assert_eq!(step(&mut pair, 1000), Some(HAS_KEYS));
                    assert_eq!(pair.pipe(side).state(), State::Disconnecting);
                    reports(io, poll, &[held]);
                    let reply = |pair: &mut Pair| {
                        gateway(pair, side, &frame(side, 2, &[]), None);
                        gateway(pair, side, &frame(side, HAS_KEYS, keys), None);
                    };
                    if cut == 0 {
                        reply(&mut pair);
                    }
                    assert_eq!(step(&mut pair, 1001), None);
                    assert_eq!(step(&mut pair, 1002), Some(3));
                    reports(io, poll, &[]);
                    assert_eq!(pair.pipe(side).state(), State::Detached);
                    if cut == 1 {
                        reply(&mut pair);
                    }
                    typing::send(&bridge, port, 2, HAS_KEYS, &[UP]);
                    reports(io, poll, &[(0, 0)]);
                    for now in 2000..2004 {
                        assert_eq!(step(&mut pair, now), None);
                        assert_eq!(pair.pipe(side).state(), State::Detached);
                    }
                    typing::send(&bridge, port, 3, 3, &[&[]]);
                    assert_eq!(step(&mut pair, 3000), None);
                    if cut == 2 {
                        reply(&mut pair);
                    }
                    assert_eq!(step(&mut pair, 3001), None);
                    let guarded = release == Release::LatchedLoss;
                    if cut == 3 {
                        let ack = frame(side, 2, &[]);
                        let (_, tx) = pair.pipe(side).gateway([&ack, &[]], 64, 0, |_| ()).unwrap();
                        assert_eq!(tx, Transmit::Blocked);
                        assert_eq!(step(&mut pair, 3001), (!guarded).then_some(2));
                    }
                    gateway(&mut pair, side, &[], Some(1));
                    if cut == 3 && !guarded {
                        return;
                    }
                    let reply_after_detach = cut != 0 && !guarded;
                    assert_eq!(step(&mut pair, 3002), reply_after_detach.then_some(2));
                    assert_eq!(
                        step(&mut pair, 3003),
                        reply_after_detach.then_some(HAS_KEYS)
                    );
                    if reply_after_detach {
                        reports(io, poll, &[held]);
                    } else {
                        reports(io, poll, &[]);
                        reply(&mut pair);
                        assert_eq!(step(&mut pair, 3004), Some(2));
                        assert_eq!(step(&mut pair, 3005), Some(HAS_KEYS));
                        reports(io, poll, &[held]);
                    }
                });
            }
        }
    }
}

#[test]
fn stopping_rf_releases_only_wireless_keys_without_a_further_radio_poll() {
    for cable in [None, Some(Left), Some(Right)] {
        session(|io, events, poll| {
            let mut pair = Pair::new(Release::LatchedLoss);
            connect(&mut pair, events);
            let bridge = Bridge::new(events);
            let port = if cable == Some(Left) {
                Port::Two
            } else {
                Port::One
            };
            if let Some(side) = cable {
                pair.pipe(side).set_online(false);
                turn(&mut pair, events, 6);
                turn(&mut pair, events, 7);
                gateway(
                    &mut pair,
                    if side == Left { Right } else { Left },
                    &[],
                    Some(20),
                );
                bridge.tick(1, [port == Port::One, port == Port::Two]);
                typing::connect(&bridge, port, 1);
                let key = if side == Left { CTRL } else { P };
                typing::send(&bridge, port, 2, HAS_KEYS, &[key]);
                reports(io, poll, &[if side == Left { (1, 0) } else { (0, 8) }]);
            }
            for (side, key) in [(Left, CTRL), (Right, P)] {
                if Some(side) != cable {
                    gateway(&mut pair, side, &frame(side, HAS_KEYS, key), None);
                }
            }
            turn(&mut pair, events, 3000);
            reports(
                io,
                poll,
                if cable.is_none() {
                    &[(1, 0), (1, 8)]
                } else {
                    &[(1, 8)]
                },
            );
            pair.disconnect(events, 4);
            let held = match cable {
                Some(Left) => (1, 0),
                Some(Right) => (0, 8),
                None => (0, 0),
            };
            if cable.is_none() {
                reports(io, poll, &[(1, 0), (0, 0)]);
            } else {
                reports(io, poll, &[held]);
            }
            pair.disconnect(events, 5);
            reports(io, poll, &[]);
            if cable.is_some() {
                typing::send(&bridge, port, 6, HAS_KEYS, &[UP]);
                reports(io, poll, &[(0, 0)]);
            }
        });
    }
}

#[test]
fn docking_after_rf_releases_the_chord_and_discards_a_queued_press() {
    use dygma_neuron_wireless::connection::{Action, Selector, Signals};

    session(|io, events, poll| {
        let mut pair = Pair::new(Release::LatchedLoss);
        connect(&mut pair, events);
        for (side, key) in [(Left, CTRL), (Right, P)] {
            gateway(&mut pair, side, &frame(side, HAS_KEYS, key), None);
        }
        turn(&mut pair, events, 6);
        reports(io, poll, &[(1, 0), (1, 8)]);
        let mut selector = Selector::new(false);
        let dock = Signals {
            vbus: Some(false),
            connectors: [true, false],
            wireless_board: true,
            rf_started: true,
            ..Default::default()
        };
        for now in [1000, 500999] {
            assert_eq!(
                pair.step(events, &mut selector, now, dock).effects.action,
                None
            );
        }
        gateway(
            &mut pair,
            Right,
            &frame(Right, HAS_KEYS, &[0, 8, 0, 0, 0]),
            None,
        );
        let last = pair.step(events, &mut selector, 501000, dock);
        assert_eq!(last.effects.action, Some(Action::Reset));
        assert_eq!(last.callbacks, [Ok(None); 2]);
        reports(io, poll, &[(1, 0), (0, 0)]);
        for side in SIDES {
            assert_eq!(pair.pipe(side).state(), State::Detached);
        }
        pair.disconnect(events, 501);
        reports(io, poll, &[]);
    });
}

#[test]
fn rf_takeover_replaces_cable_level_before_the_old_socket_times_out() {
    use dygma_neuron_wireless::connection::{Selector, Signals};
    for (side, port, name) in [(Left, Port::Two, "left"), (Right, Port::One, "right")] {
        session(|io, events, poll| {
            let mut pair = Pair::new(Release::LatchedLoss);
            let mut selector = Selector::new(false);
            let bridge = Bridge::new(events);
            bridge.tick(1, [port == Port::One, port == Port::Two]);
            typing::connect(&bridge, port, 1);
            typing::send(&bridge, port, 2, 40, &[&[37]]);
            let level = format!("wireless.battery.{name}.level\n");
            assert_eq!(request(io, poll, &level), b"37 ");
            let mut step = |pair: &mut Pair, now| {
                let signals = Signals {
                    wireless_board: true,
                    rf_started: true,
                    usb_ready: true,
                    ..Default::default()
                };
                pair.step(events, &mut selector, now, signals).callbacks[usize::from(side == Right)]
                    .unwrap()
            };
            pair.pipe(side).set_online(true);
            for i in 0..=5 {
                let data = if i == 5 {
                    frame(side, 2, &[])
                } else {
                    Vec::new()
                };
                gateway(&mut pair, side, &data, matches!(i, 2 | 5).then_some(1));
                assert_eq!(step(&mut pair, 3000 + i), (i == 5).then_some(2));
            }
            assert_eq!(request(io, poll, &level), b"");
            gateway(&mut pair, side, &frame(side, 40, &[72]), Some(2));
            assert_eq!(step(&mut pair, 4000), Some(40));
            assert_eq!(request(io, poll, &level), b"72 ");
            bridge.tick(1002, [false; 2]);
            assert_eq!(request(io, poll, &level), b"72 ");
            pair.disconnect(events, 1003);
            assert_eq!(request(io, poll, &level), b"");
        });
    }
}

#[test]
fn retiring_rf_link_keeps_the_new_cabled_level() {
    for (side, port, name) in [(Left, Port::Two, "left"), (Right, Port::One, "right")] {
        session(|io, events, poll| {
            let mut pair = Pair::new(Release::LatchedLoss);
            connect(&mut pair, events);
            let bridge = Bridge::new(events);
            bridge.tick(1, [port == Port::One, port == Port::Two]);
            typing::connect(&bridge, port, 1);
            use dygma_neuron_wireless::connection::{Selector, Signals};
            let mut selector = Selector::new(false);
            let signals = Signals {
                wireless_board: true,
                connectors: [port == Port::One, port == Port::Two],
                rf_started: true,
                usb_ready: true,
                ..Default::default()
            };
            pair.step(events, &mut selector, 1000, signals);
            assert_eq!(pair.pipe(side).state(), State::Disconnecting);
            typing::send(&bridge, port, 2, 40, &[&[37]]);
            pair.step(events, &mut selector, 2000, signals);
            pair.step(events, &mut selector, 3000, signals);
            assert_eq!(pair.pipe(side).state(), State::Detached);
            let level = format!("wireless.battery.{name}.level\n");
            assert_eq!(request(io, poll, &level), b"37 ");
            bridge.tick(1002, [false; 2]);
            assert_eq!(request(io, poll, &level), b"");
        });
    }
}

#[test]
fn untagged_scanners_do_not_receive_startup_battery_queries() {
    for release in [Release::Stock, Release::LatchedLoss] {
        session(|_, events, _| {
            let mut pair = Pair::new(release);
            connect(&mut pair, events);
            for now in (100_000..=3_000_000).step_by(100_000) {
                for side in SIDES {
                    gateway(&mut pair, side, &frame(side, 41, &[0]), None);
                }
                assert_eq!(turn(&mut pair, events, now), [Some(41); 2]);
                for side in SIDES {
                    gateway(&mut pair, side, &[], None);
                }
            }
        });
    }
}
