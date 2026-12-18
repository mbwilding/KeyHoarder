use super::{Events, session, typing::reports};
use defy_protocol::{
    Error, HAS_KEYS, MAX_RF_SIZE, Packet,
    Side::{self, Left, Right},
    rf::{self, Receive, Transmit},
};
use neuron_wireless::connection::{
    link::State,
    rf::{Pair, Release},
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
    let out = pair.dispatch(now).map(Result::unwrap);
    events.scan(&pair.matrix());
    out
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
                    payload: &[]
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
            turn(pair, events, i),
            [if i == 5 { Some(2) } else { None }; 2]
        );
    }
    for side in SIDES {
        assert_eq!(pair.pipe(side).state(), State::Connected);
        gateway(pair, side, &[], Some(2));
    }
}

#[test]
fn simultaneous_rf_chord_and_both_disconnect_orders_drain_through_blocked_usb() {
    for first in SIDES {
        session(|io, events, poll| {
            let mut pair = Pair::default();
            connect(&mut pair, events);
            io.limit_in(0x83, 0);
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
            assert_eq!(io.recv(0x83), None);
            io.limit_in(0x83, 4);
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
            pair.dispatch(7),
            [Err(Error::InvalidLength), Ok(Some(HAS_KEYS))]
        );
        events.scan(&pair.matrix());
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
                    io.limit_in(0x83, 0);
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
                    assert_eq!(io.recv(0x83), None);
                    io.limit_in(0x83, 4);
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
