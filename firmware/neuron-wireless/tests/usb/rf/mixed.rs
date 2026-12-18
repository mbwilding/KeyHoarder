use super::*;
use crate::{request, typing};
use defy_core::wired::Port;
use neuron_wireless::wired::Bridge;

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
            assert_eq!(request(io, poll, &level), b"100 ");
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
