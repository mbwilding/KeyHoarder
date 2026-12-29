#[path = "../../tests/radio_startup.rs"]
mod radio_startup;

use defy_half::{
    Half,
    coprocessor::{Frame, MAX_FRAME},
    radio::{Pipe, Radio},
};
use dygma_connection::{
    hands::Hands,
    link::{Backend, Link, Signals, State},
};
use dygma_protocol::{Error, MAX_RF_SIZE, Packet, Side, rf};

fn controller(side: Side, command: u8, payload: &[u8]) -> Vec<u8> {
    let packet = rf::outgoing(
        side,
        Packet {
            command,
            payload,
            device: 0,
            more: false,
        },
    )
    .unwrap();
    packet.write_rf(&mut [0; MAX_RF_SIZE]).unwrap().to_vec()
}

fn incoming(side: Side, bytes: &[u8]) -> Frame<'_> {
    Frame {
        command: if side == Side::Left { 0x801f } else { 0x8211 },
        payload: bytes,
    }
}

fn event(side: Side, command: u16) -> Frame<'static> {
    Frame {
        command,
        payload: if side == Side::Left { &[1] } else { &[2] },
    }
}

fn connected(half: &mut Half, side: Side) -> Radio<'_> {
    let mut radio = radio_startup::open(half, side);
    radio.receive(event(side, 0x4012)).unwrap();
    radio
}

fn read(radio: &mut Radio<'_>, side: Side, bytes: &[u8]) -> Result<(), Error> {
    radio.receive(event(side, 0x4011))?;
    assert!(radio.transmit(|request| {
        assert_eq!(request, Frame::read_pipe(side));
        true
    })?);
    radio.receive(incoming(side, bytes))
}

fn send(radio: &mut Radio<'_>, side: Side, check: impl FnOnce(Packet<'_>)) {
    submit(radio, side, check);
    radio
        .receive(Frame {
            command: 0x8002,
            payload: &[0, 0],
        })
        .unwrap();
}

fn submit(radio: &mut Radio<'_>, side: Side, check: impl FnOnce(Packet<'_>)) {
    assert!(
        radio
            .transmit(|frame| {
                let mut wire = [0; MAX_FRAME];
                let encoded = frame.encode(&mut wire).unwrap();
                let (outer, rest) = Frame::parse(encoded).unwrap();
                assert!(rest.is_empty());
                let (packet, tail) = Packet::from_rf(outer.payload).unwrap();
                assert!(tail.is_empty());
                assert_eq!(packet.device, rf::side_device(side));
                check(packet);
                true
            })
            .unwrap()
    );
}

#[test]
fn each_radio_pipe_pairs_with_the_neuron_and_refreshes_just_the_release_once() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut link = Link::default();
        link.enable(Backend::Rf);
        let mut signals = Signals {
            rf: true,
            can_send: true,
            ..Signals::default()
        };
        let mut hands = Hands::default();
        let mut radio = connected(&mut half, side);
        link.step(0, signals);
        let probe = link.step(1, signals).send.unwrap();
        assert_eq!(probe, 1);
        for byte in controller(side, probe, &[]) {
            read(&mut radio, side, &[byte]).unwrap();
        }
        assert!(!radio.transmit(|_| false).unwrap());
        send(&mut radio, side, |packet| {
            signals.command = Some(packet.command);
            let early = link.step(2, signals);
            assert!(early.detach && !early.read);
        });
        signals.command = None;
        link.step(3, signals);
        let retry = link.step(4, signals).send.unwrap();
        read(&mut radio, side, &controller(side, retry, &[])).unwrap();
        send(&mut radio, side, |packet| {
            signals.command = Some(packet.command);
            let effects = link.step(5, signals);
            assert_eq!(effects.callback, Some(2));
            assert_eq!(effects.send, Some(2));
            assert_eq!(link.state, State::Connected);
            hands.connected(packet.device, false);
        });
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| {
            assert!(!hands.keys(p).unwrap());
        });
        let mut stream = controller(side, 52, &[1, 0, 0, 0]);
        stream.extend(controller(side, 20, &[255; 4]));
        stream.extend(controller(
            side,
            21,
            &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 3, 0],
        ));
        read(&mut radio, side, &stream).unwrap();
        assert_eq!(radio.repaint().unwrap().layer(), Some(3));
        assert!(radio.repaint().is_none());
        for now in 0..50 {
            let down = (5..20).contains(&now);
            radio.advance(now, now == 5, || [0, 0, down as u8, 0, 0]);
            if now == 8 {
                radio
                    .receive(Frame {
                        command: 0x4022,
                        payload: &[1],
                    })
                    .unwrap();
                assert!(!radio.transmit(|_| false).unwrap());
            } else if matches!(now, 9 | 23 | 26) {
                send(&mut radio, side, |packet| {
                    signals.command = Some(packet.command);
                    assert_eq!(link.step(now as u64 * 1000, signals).callback, Some(10));
                    assert_eq!(hands.keys(packet).unwrap(), now != 26);
                });
                assert_eq!(hands.rows(side)[2], down as u8);
            } else if now == 10 {
                send(&mut radio, side, |p| {
                    assert_eq!((p.command, p.payload), (41, &[1][..]));
                });
            } else {
                assert!(
                    !radio
                        .transmit(|_| panic!("redundant send at {now}"))
                        .unwrap()
                );
            }
        }
        assert_eq!(hands.rows(side), [0; 5]);
        for now in 50..70 {
            radio.advance(now, now == 50, || [u8::from(now < 60); 5]);
            assert!(!radio.transmit(|_| false).unwrap());
        }
        for expected in [[1; 5], [0; 5]] {
            send(&mut radio, side, |p| {
                assert!(hands.keys(p).unwrap());
            });
            assert_eq!(hands.rows(side), expected);
        }
        read(&mut radio, side, &controller(side, 3, &[])).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        drop(radio);
        assert!(!half.online());
    }
}

#[test]
fn radio_wakes_on_columns_and_returns_to_idle_after_the_debounced_release() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        let start = u32::MAX - 11;
        assert_eq!(radio.wake(start, false).in_ms, Some(0));
        radio.advance(start, false, || [0; 5]);
        assert_eq!(radio.wake(start, false).in_ms, None);
        assert!(radio.wake(start, false).watch_columns);
        for (command, payload) in [
            (0x25, &[1][..]),
            (0x22, &[0][..]),
            (0x21, &[0x10, 0x0f][..]),
        ] {
            assert_eq!(radio.battery_request(start).unwrap().command, command);
            assert_eq!(radio.wake(start, true).in_ms, Some(200));
            radio.advance(start, false, || panic!("battery wake scanned the matrix"));
            radio
                .receive(Frame {
                    command: command | 0x8000,
                    payload,
                })
                .unwrap();
        }
        assert_eq!(radio.wake(start, true).in_ms, Some(1000));
        let mut samples = 0;
        for elapsed in 7..=25 {
            let now = start.wrapping_add(elapsed);
            radio.advance(now, elapsed == 7, || {
                samples += 1;
                [u8::from(elapsed < 22), 0, 0, 0, 0]
            });
            radio.advance(now, false, || panic!("scanned twice in one tick"));
            let wake = radio.wake(now, true);
            assert_eq!(wake.watch_columns, elapsed == 25);
            assert_eq!(wake.in_ms, Some(if elapsed == 25 { 975 } else { 1 }));
        }
        assert_eq!(samples, 19);
        let now = start.wrapping_add(1000);
        radio.advance(now, false, || panic!("idle scan"));
        assert_eq!(radio.wake(now, true).in_ms, Some(0));
        assert_eq!(radio.wake(now, false).in_ms, None);
    }
}

#[test]
fn radio_animation_and_transport_deadlines_do_not_drive_matrix_scans() {
    let side = Side::Right;
    let mut half = radio_startup::paired(side);
    let mut radio = connected(&mut half, side);
    let receive = |radio: &mut Radio<'_>, command, payload: &[u8]| {
        read(radio, side, &controller(side, command, payload)).unwrap();
    };
    radio.advance(0, false, || [0; 5]);
    radio.battery_request(0).unwrap();
    receive(&mut radio, 1, &[]);
    assert_eq!(radio.wake(0, true).in_ms, Some(0));
    assert_eq!(radio.wake(0, false).in_ms, None);
    send(&mut radio, side, |p| assert_eq!(p.command, 2));
    receive(&mut radio, 2, &[]);
    send(&mut radio, side, |p| assert_eq!(p.command, 10));
    receive(&mut radio, 52, &[1, 0, 0, 0]);
    receive(&mut radio, 20, &[255; 4]);
    receive(&mut radio, 21, &[0x1e, 0xa2, 0x0a, 0xe5, 0, 0, 0, 0]);
    let colour = radio.repaint().unwrap().rgbw(0);
    assert_eq!(radio.wake(0, true).in_ms, Some(16));
    radio.advance(16, false, || panic!("animation wake scanned the matrix"));
    assert_ne!(radio.repaint().unwrap().rgbw(0), colour);
    receive(&mut radio, 21, &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 1, 0]);
    assert_eq!(radio.wake(16, true).in_ms, Some(184));
    receive(&mut radio, 21, &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 2, 1]);
    assert_eq!(radio.repaint().unwrap().layer(), Some(2));
    assert_eq!(radio.wake(16, false).in_ms, None);
    assert!(radio.wake(16, false).watch_columns);
}

#[test]
fn pipe_events_coalesce_and_timeout_without_polling_or_accepting_late_replies() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = radio_startup::open(&mut half, side);
        let ready = || event(side, 0x4011);
        let start = u32::MAX - 99;
        radio.advance(start, false, || [0; 5]);
        assert_eq!(radio.pipe(), Pipe::Down);
        assert_eq!(radio.receive(ready()), Err(Error::UnexpectedCommand));
        radio.receive(event(side, 0x4012)).unwrap();
        assert_eq!(radio.pipe(), Pipe::Up);
        assert_eq!(
            radio.receive(Frame {
                command: 0x4013,
                payload: &[]
            }),
            Err(Error::InvalidLength)
        );
        let other = if side == Side::Left {
            Side::Right
        } else {
            Side::Left
        };
        assert_eq!(
            radio.receive(event(other, 0x4013)),
            Err(Error::UnexpectedDevice)
        );
        let read_request = |f: Frame<'_>| {
            assert_eq!(f, Frame::read_pipe(side));
            true
        };
        radio.receive(ready()).unwrap();
        radio.receive(ready()).unwrap();
        assert!(!radio.transmit(|_| false).unwrap());
        assert_eq!(radio.wake(start, false).in_ms, None);
        assert!(radio.transmit(read_request).unwrap());
        assert!(!radio.transmit(|_| panic!()).unwrap());
        assert_eq!(radio.wake(start, false).in_ms, Some(200));
        radio.receive(ready()).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        assert_eq!(
            radio.receive(incoming(other, &[])),
            Err(Error::UnexpectedDevice)
        );
        radio.receive(incoming(side, &[])).unwrap();
        assert!(radio.transmit(read_request).unwrap());
        radio.advance(99, false, || panic!());
        assert_eq!(radio.wake(99, false).in_ms, Some(1));
        radio.advance(100, false, || panic!());
        assert_eq!(radio.pipe(), Pipe::TimedOut);
        let probe = controller(side, 1, &[]);
        radio.receive(incoming(side, &probe)).unwrap();
        assert_eq!(radio.pipe(), Pipe::TimedOut);
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.receive(event(side, 0x4013)).unwrap();
        radio.receive(event(side, 0x4012)).unwrap();
        drain_request(&mut radio);
        radio.receive(DRAINED).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        read(&mut radio, side, &probe).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
    }
}

#[test]
fn release_while_awaiting_the_press_acknowledgement_is_not_lost_or_duplicated() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        for t in 0..=5 {
            radio.advance(t, t == 0, || [1; 5]);
        }
        submit(&mut radio, side, |p| assert_eq!(p.payload, [1; 5]));
        for t in 6..=11 {
            radio.advance(t, false, || [0; 5]);
        }
        assert_eq!(radio.wake(11, true).in_ms, Some(194));
        assert!(radio.battery_request(11).is_none());
        let ack = |payload| Frame {
            command: 0x8002,
            payload,
        };
        assert_eq!(radio.receive(ack(&[0])), Err(Error::InvalidLength));
        assert_eq!(
            radio.receive(incoming(side, &[])),
            Err(Error::UnexpectedCommand)
        );
        radio.receive(ack(&[2, 0])).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.receive(ack(&[0, 0])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        assert_eq!(radio.receive(ack(&[0, 0])), Err(Error::UnexpectedCommand));
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn a_release_refresh_survives_wrap_and_backpressure_without_scanning_again() {
    for side in [Side::Left, Side::Right] {
        for ack in [&[][..], rf::Handover::ACCEPT] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            let start = u32::MAX - 12;
            assert!(radio.battery_request(start).is_some());
            confirmed_tap(&mut radio, side, start, ack);
            let released = start.wrapping_add(11);
            assert_eq!(radio.wake(released, true).in_ms, Some(3));
            radio.advance(0, false, || panic!());
            assert!(!radio.transmit(|_| panic!()).unwrap());
            assert_eq!(radio.wake(0, true).in_ms, Some(1));
            radio.advance(1, false, || panic!());
            assert!(!radio.transmit(|_| false).unwrap());
            assert_eq!(radio.wake(1, false).in_ms, None);
            radio.receive(event(side, 0x4011)).unwrap();
            send(&mut radio, side, |p| {
                assert_eq!(p.payload, released_rows(ack))
            });
            read_request(&mut radio, side);
            radio.receive(incoming(side, &[])).unwrap();
            if !ack.is_empty() {
                assert_eq!(radio.wake(1, true).in_ms, Some(6));
                radio.advance(6, false, || panic!());
                assert!(!radio.transmit(|_| panic!()).unwrap());
                radio.advance(7, false, || panic!());
                send(&mut radio, side, |p| assert!(p.payload.is_empty()));
            }
            radio.advance(20, false, || panic!());
            assert!(!radio.transmit(|_| panic!()).unwrap());
            assert_eq!(radio.wake(20, true).in_ms, Some(167));
        }
    }
}

fn released_rows(ack: &[u8]) -> &'static [u8] {
    if ack.is_empty() { &[0; 5] } else { &[] }
}

fn confirmed_tap(radio: &mut Radio<'_>, side: Side, start: u32, ack: &[u8]) {
    read(radio, side, &controller(side, 1, &[])).unwrap();
    send(radio, side, |p| assert_eq!(p.command, 2));
    read(radio, side, &controller(side, 2, ack)).unwrap();
    send(radio, side, |p| assert_eq!(p.payload, released_rows(ack)));
    for t in 0..=11 {
        let rows = [u8::from(t < 6); 5];
        radio.advance(start.wrapping_add(t), t == 0, || rows);
        if t == 5 || t == 11 {
            send(radio, side, |p| {
                assert_eq!(p.payload, if t == 11 { released_rows(ack) } else { &rows })
            });
        }
    }
}

#[test]
fn a_fragmented_read_can_only_defer_the_last_refresh_briefly() {
    for side in [Side::Left, Side::Right] {
        for complete in [false, true] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            assert!(radio.battery_request(0).is_some());
            confirmed_tap(&mut radio, side, 0, rf::Handover::ACCEPT);
            radio.advance(14, false, || panic!());
            send(&mut radio, side, |p| assert!(p.payload.is_empty()));
            let frame = controller(side, 20, &[255; 4]);
            read(&mut radio, side, &frame[..2]).unwrap();
            radio.advance(20, false, || panic!());
            assert!(!radio.transmit(|_| panic!()).unwrap());
            assert_eq!(radio.wake(20, true).in_ms, Some(12));
            if complete {
                read(&mut radio, side, &frame[2..]).unwrap();
            } else {
                radio.advance(32, false, || panic!());
            }
            send(&mut radio, side, |p| assert!(p.payload.is_empty()));
            radio.advance(50, false, || panic!());
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

#[test]
fn alternate_press_bits_require_an_explicit_ack_on_every_connection() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        let mut now = 0;
        for ack in [&[][..], rf::Handover::ACCEPT, &[]] {
            read(&mut radio, side, &controller(side, 1, &[])).unwrap();
            send(&mut radio, side, |p| {
                assert_eq!(p.payload, rf::Handover::OFFER)
            });
            read(&mut radio, side, &controller(side, 2, ack)).unwrap();
            send(&mut radio, side, |p| {
                assert_eq!(p.payload, released_rows(ack))
            });
            for tap in 0..2 {
                for down in [true, false] {
                    let rows = [0, 0, u8::from(down), 0, 0];
                    for t in 0..=5 {
                        radio.advance(now, t == 0 && down, || rows);
                        now += 1;
                    }
                    send(&mut radio, side, |p| {
                        if !down {
                            assert_eq!(p.payload, released_rows(ack));
                        } else if !ack.is_empty() && tap == 1 {
                            assert_eq!(p.payload, [0, 0, 1, 0, 0, 1]);
                        } else {
                            assert_eq!(p.payload, rows);
                        }
                    });
                }
            }
        }
    }
}

#[test]
fn newer_keys_and_link_changes_cancel_the_release_refresh() {
    #[derive(Debug)]
    enum Change {
        Press,
        Reconnect,
        Cable,
        Disconnect,
        Probe,
    }
    use Change::*;
    for side in [Side::Left, Side::Right] {
        for change in [Press, Reconnect, Cable, Disconnect, Probe] {
            for ack in [&[][..], rf::Handover::ACCEPT] {
                let mut half = radio_startup::paired(side);
                let mut radio = connected(&mut half, side);
                confirmed_tap(&mut radio, side, 0, ack);
                let start = if ack.is_empty() {
                    12
                } else {
                    radio.advance(14, false, || panic!());
                    send(&mut radio, side, |p| assert!(p.payload.is_empty()));
                    15
                };
                match change {
                    Press => {
                        for t in start..=start + 5 {
                            radio.advance(t, t == start, || [2; 5]);
                        }
                        send(&mut radio, side, |p| assert_eq!(p.payload, [2; 5]));
                    }
                    Reconnect => {
                        radio.receive(event(side, 0x4013)).unwrap();
                        radio.receive(event(side, 0x4012)).unwrap();
                    }
                    Cable => {
                        radio.cable();
                        radio.resume(start).unwrap();
                    }
                    Disconnect => read(&mut radio, side, &controller(side, 3, &[])).unwrap(),
                    Probe => {
                        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
                        send(&mut radio, side, |p| assert_eq!(p.command, 2));
                    }
                }
                radio.advance(70, false, || [2; 5]);
                assert!(
                    !radio
                        .transmit(|_| panic!("stale refresh {change:?}"))
                        .unwrap()
                );
            }
        }
    }
}

#[test]
fn a_released_tap_at_the_write_deadline_resynchronises_only_once_on_the_same_pipe() {
    for side in [Side::Left, Side::Right] {
        for reconnect in [false, true] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            read(&mut radio, side, &controller(side, 1, &[])).unwrap();
            send(&mut radio, side, |p| assert_eq!(p.command, 2));
            read(&mut radio, side, &controller(side, 2, &[])).unwrap();
            send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
            for t in 0..=11 {
                radio.advance(t, t == 0, || [u8::from(t < 6); 5]);
                if t == 5 {
                    submit(&mut radio, side, |p| assert_eq!(p.payload, [1; 5]));
                }
            }
            radio.advance(204, false, || panic!());
            assert!(!radio.transmit(|_| panic!()).unwrap());
            radio.advance(205, false, || panic!());
            assert!(!radio.transmit(|_| false).unwrap());
            if reconnect {
                radio.receive(event(side, 0x4013)).unwrap();
                radio.receive(event(side, 0x4012)).unwrap();
            } else {
                send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
            }
            drain_request(&mut radio);
            radio
                .receive(Frame {
                    command: 0x8002,
                    payload: &[0, 0],
                })
                .unwrap();
            assert!(!radio.transmit(|_| panic!()).unwrap());
            radio.receive(DRAINED).unwrap();
            if !reconnect {
                submit(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
                radio.advance(405, false, || panic!());
                assert_eq!(radio.pipe(), Pipe::TimedOut);
            }
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

#[test]
fn uncertain_key_delivery_queues_one_release_and_never_replays_the_press() {
    for rejected in [false, true] {
        let side = Side::Right;
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        for t in 0..=5 {
            radio.advance(t, t == 0, || [1; 5]);
        }
        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        submit(&mut radio, side, |p| assert_eq!(p.payload, [1; 5]));
        if rejected {
            radio
                .receive(Frame {
                    command: 0x8002,
                    payload: &[7, 0],
                })
                .unwrap();
            assert_eq!(radio.pipe(), Pipe::Rejected(7));
        } else {
            radio.advance(205, false, || [1; 5]);
            assert_eq!(radio.pipe(), Pipe::AwaitingRelease);
        }
        let stopped = radio.pipe();
        assert!(!radio.transmit(|_| false).unwrap());
        submit(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        for code in [7, 2, 0] {
            radio
                .receive(Frame {
                    command: 0x8002,
                    payload: &[code, 0],
                })
                .unwrap();
            assert_eq!(radio.pipe(), stopped);
        }
        radio.advance(405, false, || [1; 5]);
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.receive(event(side, 0x4013)).unwrap();
        radio.receive(event(side, 0x4012)).unwrap();
        drain_request(&mut radio);
        radio.receive(DRAINED).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn loss_forgets_partial_packets_and_queued_taps_but_keeps_current_keys() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        let probe = controller(side, 1, &[]);
        let ack = controller(side, 2, &[]);
        let handshake = |radio: &mut Radio<'_>| {
            read(radio, side, &probe).unwrap();
            send(radio, side, |p| assert_eq!(p.command, 2));
            read(radio, side, &ack).unwrap();
        };
        handshake(&mut radio);
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        read(&mut radio, side, &probe[..3]).unwrap();
        for t in 0..=25 {
            radio.advance(t, t == 0 || t == 20, || {
                [if t < 10 {
                    1
                } else if t < 20 {
                    0
                } else {
                    2
                }; 5]
            });
        }
        assert!(!radio.transmit(|_| false).unwrap());
        radio.receive(event(side, 0x4013)).unwrap();
        assert_eq!(radio.pipe(), Pipe::Down);
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.receive(event(side, 0x4012)).unwrap();
        handshake(&mut radio);
        send(&mut radio, side, |p| assert_eq!(p.payload, [2; 5]));
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio
            .receive(Frame {
                command: 0x4001,
                payload: &[],
            })
            .unwrap();
        assert_eq!(radio.pipe(), Pipe::Restarted);
        assert_eq!(
            radio.receive(event(side, 0x4012)),
            Err(Error::UnexpectedCommand)
        );
        assert!(radio.battery_request(26).is_none());
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn wrong_pipe_sender_and_bad_crc_never_start_a_session() {
    let mut half = radio_startup::paired(Side::Right);
    let mut radio = connected(&mut half, Side::Right);
    let probe = controller(Side::Right, 1, &[]);
    assert_eq!(
        radio.receive(incoming(Side::Left, &probe)),
        Err(Error::UnexpectedDevice)
    );
    let mut bytes = [0; MAX_RF_SIZE];
    let forged = Packet {
        device: 5,
        command: 1,
        payload: &[],
        more: false,
    }
    .write_rf(&mut bytes)
    .unwrap();
    assert_eq!(
        read(&mut radio, Side::Right, forged),
        Err(Error::UnexpectedDevice)
    );
    let mut bad = controller(Side::Right, 52, &probe);
    bad[5] ^= 1;
    assert_eq!(read(&mut radio, Side::Right, &bad), Err(Error::InvalidCrc));
    assert!(!radio.transmit(|_| panic!()).unwrap());
    read(&mut radio, Side::Right, &probe).unwrap();
    send(&mut radio, Side::Right, |p| assert_eq!(p.command, 2));
}

#[test]
fn framed_startup_waits_for_each_valid_reply_and_resumes_after_damage() {
    use defy_half::coprocessor::{Decoder, Startup, StartupState};
    let mut startup = Startup::new(0, 0, 200);
    let mut decoder = Decoder::default();
    for (command, payload) in [(1, &[1][..]), (4, &[7; 6][..]), (5, &[3; 8][..])] {
        assert!(startup.complete().is_none());
        let t = u32::from(command) * 10;
        assert_eq!(
            startup.advance(t, |query| {
                assert_eq!(query.command, command);
                assert!(query.payload.is_empty());
                true
            }),
            StartupState::WaitMs(200)
        );
        assert_eq!(
            startup.advance(t + 1, |_| panic!()),
            StartupState::WaitMs(199)
        );
        let reply = command | 0x8000;
        assert!(
            startup
                .accept(
                    t + 2,
                    Frame {
                        command: reply,
                        payload: &[]
                    }
                )
                .is_err()
        );
        let mut scratch = [0; MAX_FRAME];
        let encoded = Frame {
            command: reply,
            payload,
        }
        .encode(&mut scratch)
        .unwrap();
        for byte in encoded {
            decoder
                .receive(&[*byte], |f| startup.accept(t + 3, f).unwrap())
                .unwrap();
        }
    }
    assert_eq!(startup.complete(), Some(([7; 6], [3; 8])));
    assert_eq!(startup.advance(60, |_| panic!()), StartupState::Ready);
    let mut scratch = [0; MAX_FRAME];
    let full = Frame {
        command: 0x801f,
        payload: &[0; 64],
    }
    .encode(&mut scratch)
    .unwrap();
    let mut burst = full.to_vec();
    let mut nested = [0; 8];
    let inner = Frame {
        command: 0x4021,
        payload: &[],
    }
    .encode(&mut nested)
    .unwrap();
    burst[7..15].copy_from_slice(inner);
    burst.extend(full);
    burst.extend(full);
    for split in 0..=burst.len() {
        let mut decoder = Decoder::default();
        let mut delivered = 0;
        let mut errors = 0;
        for part in [&burst[..split], &burst[split..]] {
            if let Err(e) = decoder.receive(part, |f| {
                assert_eq!(f.payload, [0; 64]);
                delivered += 1;
            }) {
                assert_eq!(e, Error::InvalidCrc);
                errors += 1;
            }
        }
        assert_eq!((delivered, errors), (2, 1));
    }
}

#[test]
fn startup_stays_silent_until_the_board_deadline_and_stops_on_timeout() {
    use defy_half::coprocessor::{Startup, StartupState::*};
    let start = u32::MAX - 399;
    let mut startup = Startup::new(start, 350, 200);
    assert_eq!(startup.advance(start, |_| panic!()), WaitMs(350));
    assert_eq!(startup.advance(start + 349, |_| panic!()), WaitMs(1));
    assert_eq!(startup.advance(start + 350, |_| false), Blocked);
    let reply = || Frame {
        command: 0x8001,
        payload: &[1],
    };
    assert!(startup.accept(start + 350, reply()).is_err());
    assert_eq!(
        startup.advance(start + 351, |frame| {
            assert_eq!(frame.command, 1);
            true
        }),
        WaitMs(200)
    );
    assert_eq!(startup.advance(150, |_| panic!()), WaitMs(1));
    assert!(startup.accept(151, reply()).is_err());
    assert_eq!(startup.advance(151, |_| panic!()), TimedOut);
    assert_eq!(startup.advance(start + 352, |_| panic!()), TimedOut);
    let mut reset = Startup::new(u32::MAX - 9, 350, 200);
    assert_eq!(reset.advance(339, |_| panic!()), WaitMs(1));
    assert_eq!(reset.advance(340, |_| true), WaitMs(200));
    assert!(reset.accept(341, reply()).is_ok());
    assert_eq!(reset.advance(342, |frame| frame.command == 4), WaitMs(200));
    assert_eq!(reset.advance(542, |_| panic!()), TimedOut);
}

#[test]
fn telemetry_during_startup_preserves_the_deadline_and_expires_on_restart() {
    use defy_half::coprocessor::StartupState::*;
    let mut half = radio_startup::paired(Side::Left);
    for restart in [false, true] {
        let mut setup = half.start_radio(0, 0, 200).unwrap();
        assert_eq!(setup.advance(0, |_| true), WaitMs(200));
        setup
            .accept(
                199,
                Frame {
                    command: 0x4025,
                    payload: &[1],
                },
            )
            .unwrap();
        assert_eq!(setup.advance(199, |_| panic!()), WaitMs(1));
        if restart {
            setup
                .accept(
                    199,
                    Frame {
                        command: 0x4001,
                        payload: &[],
                    },
                )
                .unwrap();
            assert_eq!(setup.advance(200, |_| panic!()), Restarted);
        } else {
            assert_eq!(setup.advance(200, |_| panic!()), TimedOut);
        }
        assert!(setup.finish().is_none());
        let first = half.battery_request(200).unwrap();
        assert_eq!(first.command, if restart { 0x25 } else { 0x22 });
    }
}

#[test]
fn startup_requires_pairing_and_never_opens_after_an_error_or_restart() {
    use defy_half::coprocessor::StartupState::*;
    let mut half = Half::new(Side::Right);
    assert!(half.start_radio(0, 0, 200).is_none());
    for bytes in [[0; 4], [0xff; 4]] {
        let mut half = Half::with_stored_address(Side::Right, bytes);
        assert!(half.start_radio(0, 0, 200).is_none());
    }
    let mut half = radio_startup::paired(Side::Right);
    assert!(half.start_radio(0, 0, 0).is_none());
    assert!(half.start_radio(0, 0, 200).unwrap().finish().is_none());
    let start = u32::MAX - 49;
    for failed in 0..5 {
        for state in [Rejected(0x102), Rejected(0x10b), TimedOut, Restarted] {
            let mut startup = half.start_radio(start, 0, 100).unwrap();
            let reply = |command, payload| Frame { command, payload };
            for frame in [
                reply(0x8001, &[1][..]),
                reply(0x8004, &[42; 6][..]),
                reply(0x8005, &[0; 8][..]),
            ]
            .into_iter()
            .chain((0..failed).map(|_| reply(0x8002, &[0, 0])))
            {
                assert_eq!(startup.advance(start, |_| true), WaitMs(100));
                startup.accept(start, frame).unwrap();
            }
            assert_eq!(startup.advance(start, |_| true), WaitMs(100));
            assert_eq!(
                startup.accept(start, reply(0x8002, &[0])),
                Err(Error::InvalidLength)
            );
            assert_eq!(
                startup.accept(start, reply(0x8005, &[0; 8])),
                Err(Error::UnexpectedCommand)
            );
            match state {
                Rejected(code) => startup
                    .accept(
                        start,
                        Frame {
                            command: 0x8002,
                            payload: &code.to_le_bytes(),
                        },
                    )
                    .unwrap(),
                Restarted => startup.accept(start, reply(0x4001, &[])).unwrap(),
                TimedOut => {
                    startup.accept(49, reply(0x8002, &[2, 0])).unwrap();
                    assert_eq!(startup.advance(49, |_| panic!()), WaitMs(1));
                }
                _ => unreachable!(),
            }
            assert_eq!(
                startup.accept(50, reply(0x8002, &[0, 0])),
                Err(Error::UnexpectedCommand)
            );
            assert_eq!(startup.advance(50, |_| panic!()), state);
            assert!(startup.finish().is_none());
        }
    }
}

#[test]
fn a_radio_packet_cannot_change_the_cable_pairing() {
    let side = Side::Left;
    let mut half = radio_startup::paired(side);
    let mut radio = connected(&mut half, side);
    let change = controller(side, rf::RF_ADDRESS, &[9, 8, 7, 6]);
    assert_eq!(
        read(&mut radio, side, &change),
        Err(Error::UnexpectedCommand)
    );
    drop(radio);
    assert_eq!(half.rf_address(), Some(radio_startup::address()));
}

const DRAINED: Frame<'static> = Frame {
    command: 0x8001,
    payload: &[1],
};

fn drain_request(radio: &mut Radio<'_>) {
    assert!(
        radio
            .transmit(|f| {
                assert_eq!(
                    f,
                    Frame {
                        command: 1,
                        payload: &[]
                    }
                );
                true
            })
            .unwrap()
    );
}

fn read_request(radio: &mut Radio<'_>, side: Side) {
    assert!(
        radio
            .transmit(|f| {
                assert_eq!(f, Frame::read_pipe(side));
                true
            })
            .unwrap()
    );
}

#[test]
fn repeated_notifications_and_chatter_do_not_extend_the_read_delay() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        let start = u32::MAX - 1;
        assert!(radio.battery_request(start).is_some());
        for t in 0..=3 {
            let now = start.wrapping_add(t);
            radio.advance(now, t == 0, || [1 << t; 5]);
            radio.receive(event(side, 0x4011)).unwrap();
            if t == 3 {
                read_request(&mut radio, side);
                radio.receive(incoming(side, &[])).unwrap();
            } else {
                assert!(!radio.transmit(|_| panic!()).unwrap());
                assert_eq!(radio.wake(now, true).in_ms, Some(1));
            }
        }
        radio.advance(2, false, || [0; 5]);
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn split_full_and_empty_reads_wait_for_the_next_data_notification() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        radio.advance(1, false, || [0; 5]);
        let probe = controller(side, 1, &[]);
        read(&mut radio, side, &probe[..2]).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.receive(event(side, 0x4011)).unwrap();
        read_request(&mut radio, side);
        radio.receive(incoming(side, &[])).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        read(&mut radio, side, &probe[2..]).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));

        let layer = |n| controller(side, 21, &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, n, 0]);
        let burst: Vec<_> = (1..=4).flat_map(layer).collect();
        assert_eq!(burst.len(), 64);
        read(&mut radio, side, &burst).unwrap();
        assert_eq!(radio.repaint().unwrap().layer(), Some(4));
        let next = layer(5);
        for part in next.chunks(3) {
            assert!(!radio.transmit(|_| panic!()).unwrap());
            radio.receive(event(side, 0x4011)).unwrap();
            assert!(!radio.transmit(|_| false).unwrap());
            read_request(&mut radio, side);
            radio.receive(incoming(side, part)).unwrap();
        }
        assert_eq!(radio.repaint().unwrap().layer(), Some(5));
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn a_latched_notification_survives_a_link_change_before_the_read() {
    for side in [Side::Left, Side::Right] {
        for submitted in [false, true] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            radio.advance(1, false, || [0; 5]);
            radio.receive(event(side, 0x4011)).unwrap();
            if submitted {
                read_request(&mut radio, side);
            } else {
                assert!(!radio.transmit(|_| false).unwrap());
            }
            radio.receive(event(side, 0x4013)).unwrap();
            assert!(!radio.transmit(|_| panic!()).unwrap());
            radio.receive(event(side, 0x4012)).unwrap();
            if submitted {
                drain_request(&mut radio);
                radio.receive(DRAINED).unwrap();
            }
            read_request(&mut radio, side);
            radio
                .receive(incoming(side, &controller(side, 1, &[])))
                .unwrap();
            send(&mut radio, side, |p| assert_eq!(p.command, 2));
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

#[test]
fn a_read_rejected_during_a_short_outage_gets_only_one_retry() {
    for side in [Side::Left, Side::Right] {
        for repeated in [false, true] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            let rejected = Frame {
                command: 0x8002,
                payload: &[8, 1],
            };
            radio.receive(event(side, 0x4011)).unwrap();
            read_request(&mut radio, side);
            radio.receive(rejected).unwrap();
            drain_request(&mut radio);
            radio.receive(DRAINED).unwrap();
            read_request(&mut radio, side);
            if repeated {
                radio
                    .receive(Frame {
                        command: 0x8002,
                        payload: &[8, 1],
                    })
                    .unwrap();
                assert_eq!(radio.pipe(), Pipe::Rejected(0x108));
            } else {
                radio
                    .receive(incoming(side, &controller(side, 1, &[])))
                    .unwrap();
                send(&mut radio, side, |p| assert_eq!(p.command, 2));
            }
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

#[test]
fn reconnect_drains_a_cancelled_read_without_consuming_new_notifications() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        radio.advance(10, false, || [0; 5]);
        radio.receive(event(side, 0x4011)).unwrap();
        read_request(&mut radio, side);
        radio.receive(event(side, 0x4013)).unwrap();
        radio.receive(event(side, 0x4012)).unwrap();
        radio.receive(event(side, 0x4011)).unwrap();
        assert!(radio.battery_request(10).is_none());
        assert!(!radio.transmit(|_| false).unwrap());
        assert_eq!(radio.wake(10, false).in_ms, None);
        assert_eq!(radio.wake(10, true).in_ms, Some(0));
        drain_request(&mut radio);
        let stale = controller(side, 1, &[]);
        radio.receive(incoming(side, &stale)).unwrap();
        assert_eq!(
            radio.receive(Frame {
                command: 0x8001,
                payload: &[2]
            }),
            Err(Error::InvalidLength)
        );
        radio.receive(event(side, 0x4011)).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        assert_eq!(radio.wake(15, true).in_ms, Some(195));
        radio.receive(DRAINED).unwrap();
        assert_eq!(radio.wake(15, true).in_ms, Some(0));
        read_request(&mut radio, side);
        radio.receive(incoming(side, &[])).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn only_a_prompt_cable_handover_keeps_taps_during_the_handshake() {
    let start = u32::MAX - 8;
    let window = dygma_protocol::FAST_DISCONNECT_MS;
    for side in [Side::Left, Side::Right] {
        for (age, loss) in [(window - 1, false), (window, false), (window - 1, true)] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            radio.cable();
            radio.resume(start).unwrap();
            for ms in 0..=11 {
                radio.advance(start.wrapping_add(ms), ms == 0, || [u8::from(ms < 6); 5]);
                assert!(!radio.transmit(|_| panic!("sent before handshake")).unwrap());
            }
            if loss {
                radio.receive(event(side, 0x4013)).unwrap();
                radio.receive(event(side, 0x4012)).unwrap();
            }
            read(&mut radio, side, &controller(side, 1, &[])).unwrap();
            send(&mut radio, side, |p| assert_eq!(p.command, 2));
            radio.advance(start.wrapping_add(age), false, || panic!("idle matrix"));
            assert!(
                !radio
                    .transmit(|_| panic!("sent before acknowledgement"))
                    .unwrap()
            );
            read(&mut radio, side, &controller(side, 2, &[])).unwrap();
            if !loss && age < window {
                send(&mut radio, side, |p| assert_eq!(p.payload, [1; 5]));
            }
            send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
            assert!(!radio.transmit(|_| panic!("duplicate")).unwrap());
        }
    }
}

#[test]
fn cable_takeover_drops_unconfirmed_keys_but_keeps_a_pending_status_query() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        let probe = controller(side, 1, &[]);
        let ack = controller(side, 2, &[]);
        read(&mut radio, side, &probe).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &ack).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        for t in 0..=5 {
            radio.advance(t, t == 0, || [1; 5]);
        }
        submit(&mut radio, side, |p| assert_eq!(p.payload, [1; 5]));
        radio.cable();
        radio
            .receive(Frame {
                command: 0x8002,
                payload: &[0, 0],
            })
            .unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.resume(30).unwrap();
        drain_request(&mut radio);
        radio.cable();
        radio.receive(event(side, 0x4011)).unwrap();
        radio.resume(40).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.receive(DRAINED).unwrap();
        for t in 40..=45 {
            radio.advance(t, false, || [0; 5]);
        }
        read_request(&mut radio, side);
        radio.receive(incoming(side, &probe)).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &ack).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn old_acknowledgements_cannot_confirm_the_next_handshake() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        let probe = controller(side, 1, &[]);
        read(&mut radio, side, &probe).unwrap();
        submit(&mut radio, side, |p| assert_eq!(p.command, 2));
        radio.receive(event(side, 0x4013)).unwrap();
        radio.receive(event(side, 0x4012)).unwrap();
        drain_request(&mut radio);
        radio.receive(event(side, 0x4013)).unwrap();
        radio.receive(event(side, 0x4012)).unwrap();
        for code in [2, 0, 7] {
            radio
                .receive(Frame {
                    command: 0x8002,
                    payload: &[code, 0],
                })
                .unwrap();
            assert_eq!(radio.pipe(), Pipe::Up);
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
        radio.receive(DRAINED).unwrap();
        read(&mut radio, side, &probe).unwrap();
        submit(&mut radio, side, |p| assert_eq!(p.command, 2));
        radio.receive(event(side, 0x4011)).unwrap();
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio
            .receive(Frame {
                command: 0x8002,
                payload: &[0, 0],
            })
            .unwrap();
        read_request(&mut radio, side);
        radio
            .receive(incoming(side, &controller(side, 2, &[])))
            .unwrap();
        send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
    }
}

fn held_during_sync(half: &mut Half, side: Side, base: u32) -> Radio<'_> {
    let mut radio = connected(half, side);
    for t in 0..=5 {
        radio.advance(base.wrapping_add(t), t == 0, || [1; 5]);
    }
    read(&mut radio, side, &controller(side, 1, &[])).unwrap();
    send(&mut radio, side, |p| assert_eq!(p.command, 2));
    read(&mut radio, side, &controller(side, 2, &[])).unwrap();
    send(&mut radio, side, |p| assert_eq!(p.payload, [1; 5]));
    radio.receive(event(side, 0x4011)).unwrap();
    read_request(&mut radio, side);
    radio
        .receive(Frame {
            command: 0x8002,
            payload: &[8, 1],
        })
        .unwrap();
    drain_request(&mut radio);
    radio
}

#[test]
fn only_a_queued_final_release_shortens_both_sync_deadlines() {
    for side in [Side::Left, Side::Right] {
        for base in [0u32, u32::MAX - 34] {
            for released in [false, true] {
                let mut half = radio_startup::paired(side);
                let mut radio = held_during_sync(&mut half, side, base);
                let tick = |t| base.wrapping_add(t);
                let limit = if released {
                    dygma_protocol::FAST_DISCONNECT_MS
                } else {
                    200
                };
                let rows = if released { [0; 5] } else { [1; 5] };
                for t in 6..5 + limit {
                    radio.advance(tick(t), false, || rows);
                    assert!(!radio.transmit(|_| panic!()).unwrap());
                }
                radio.advance(tick(5 + limit), false, || rows);
                assert!(radio.transmit(|q| q.command == 4).unwrap());
                radio.receive(DRAINED).unwrap();
                radio.advance(tick(4 + 2 * limit), false, || rows);
                assert_eq!(radio.pipe(), Pipe::Up);
                assert_eq!(radio.wake(tick(4 + 2 * limit), true).in_ms, Some(1));
                radio.advance(tick(5 + 2 * limit), false, || rows);
                assert!(
                    radio
                        .transmit(|q| q.command == 5 && q.payload.is_empty())
                        .unwrap()
                );
                radio.advance(tick(13 + 2 * limit), false, || rows);
                assert_eq!(radio.pipe(), Pipe::Releasing);
                send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
                assert_eq!(radio.pipe(), Pipe::NeedsStartup);
            }
        }
    }
}

#[test]
fn a_reply_just_before_either_release_deadline_keeps_the_session() {
    for side in [Side::Left, Side::Right] {
        for fallback in [false, true] {
            let mut half = radio_startup::paired(side);
            let mut radio = held_during_sync(&mut half, side, 0);
            let limit = dygma_protocol::FAST_DISCONNECT_MS;
            for t in 6..5 + limit {
                radio.advance(t, false, || [0; 5]);
            }
            if fallback {
                radio.advance(5 + limit, false, || panic!());
                assert!(radio.transmit(|q| q.command == 4).unwrap());
                radio.receive(DRAINED).unwrap();
                radio.advance(4 + 2 * limit, false, || panic!());
                radio
                    .receive(Frame {
                        command: 0x8004,
                        payload: &[42; 6],
                    })
                    .unwrap();
            } else {
                radio.receive(DRAINED).unwrap();
            }
            read_request(&mut radio, side);
            radio.receive(incoming(side, &[])).unwrap();
            send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
            assert_eq!(radio.pipe(), Pipe::Up);
        }
    }
}

#[test]
fn a_final_release_cannot_cross_into_another_session() {
    use Pipe::{NeedsStartup, Releasing, Restarted};

    let side = Side::Right;
    let reply = |command, payload| Frame { command, payload };
    for (late, result, expected) in [
        (event(side, 0x4013), Ok(()), NeedsStartup),
        (reply(0x4001, &[]), Ok(()), Restarted),
        (
            reply(0x8004, &[1; 6]),
            Err(Error::UnexpectedDevice),
            NeedsStartup,
        ),
        (reply(0x8004, &[42; 6]), Ok(()), Releasing),
        (reply(0x8005, &[0; 8]), Ok(()), Releasing),
    ] {
        let mut half = radio_startup::paired(side);
        let mut radio = held_during_sync(&mut half, side, 0);
        radio.advance(205, false, || [1; 5]);
        assert!(radio.transmit(|q| q.command == 4).unwrap());
        radio.advance(405, false, || [1; 5]);
        assert!(radio.transmit(|q| q.command == 5).unwrap());
        radio.advance(413, false, || [1; 5]);
        assert_eq!(radio.pipe(), Pipe::Releasing);
        assert_eq!(radio.wake(413, false).in_ms, Some(1));
        assert_eq!(radio.wake(413, true).in_ms, Some(0));
        assert!(radio.battery_request(413).is_none());
        assert!(!radio.transmit(|_| false).unwrap());
        assert_eq!(radio.receive(late), result);
        assert_eq!(radio.pipe(), expected);
        if expected == Releasing {
            send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
            assert_eq!(radio.pipe(), NeedsStartup);
        }
        assert!(!radio.transmit(|_| panic!()).unwrap());
    }
}

#[test]
fn two_missing_sync_replies_stop_the_session_across_wrap_without_reissuing() {
    let side = Side::Left;
    let mut half = radio_startup::paired(side);
    let mut radio = connected(&mut half, side);
    radio.advance(u32::MAX - 99, false, || [0; 5]);
    radio.receive(event(side, 0x4011)).unwrap();
    read_request(&mut radio, side);
    radio.receive(event(side, 0x4013)).unwrap();
    radio.receive(event(side, 0x4012)).unwrap();
    drain_request(&mut radio);
    radio.receive(event(side, 0x4013)).unwrap();
    radio.advance(99, false, || panic!());
    assert_eq!(radio.wake(99, true).in_ms, Some(1));
    radio.advance(100, false, || panic!());
    assert_eq!(radio.pipe(), Pipe::Down);
    assert!(!radio.transmit(|_| panic!()).unwrap());
    radio.receive(event(side, 0x4012)).unwrap();
    assert!(!radio.transmit(|_| false).unwrap());
    radio.advance(300, false, || panic!());
    assert_eq!(radio.wake(300, false).in_ms, None);
    assert_eq!(radio.wake(300, true).in_ms, Some(0));
    assert!(
        radio
            .transmit(|q| q.command == 4 && q.payload.is_empty())
            .unwrap()
    );
    radio.receive(DRAINED).unwrap();
    radio.advance(499, false, || panic!());
    assert_eq!(radio.wake(499, true).in_ms, Some(1));
    radio.advance(500, false, || panic!());
    assert_eq!(radio.pipe(), Pipe::NeedsStartup);
    assert_eq!(radio.wake(500, true).in_ms, None);
    for frame in [DRAINED, event(side, 0x4012)] {
        assert_eq!(radio.receive(frame), Err(Error::UnexpectedCommand));
    }
    radio.receive(event(side, 0x4011)).unwrap();
    assert_eq!(radio.pipe(), Pipe::NeedsStartup);
    assert_eq!(radio.wake(500, true).in_ms, None);
    assert!(!radio.transmit(|_| panic!()).unwrap());
    assert!(radio.battery_request(501).is_none());
    radio
        .receive(Frame {
            command: 0x4001,
            payload: &[],
        })
        .unwrap();
    assert_eq!(radio.pipe(), Pipe::Restarted);
    drop(radio);
    let mut radio = connected(&mut half, side);
    read(&mut radio, side, &controller(side, 1, &[])).unwrap();
    send(&mut radio, side, |p| assert_eq!(p.command, 2));
}

#[test]
fn an_unrecognised_device_cannot_complete_recovery() {
    let side = Side::Right;
    let mut half = radio_startup::paired(side);
    let mut radio = connected(&mut half, side);
    radio.advance(0, false, || [0; 5]);
    radio.receive(event(side, 0x4011)).unwrap();
    read_request(&mut radio, side);
    radio.receive(event(side, 0x4013)).unwrap();
    radio.receive(event(side, 0x4012)).unwrap();
    drain_request(&mut radio);
    radio.advance(200, false, || panic!());
    assert!(radio.transmit(|q| q.command == 4).unwrap());
    assert_eq!(
        radio.receive(Frame {
            command: 0x8004,
            payload: &[0; 5]
        }),
        Err(Error::InvalidLength)
    );
    assert_eq!(radio.pipe(), Pipe::Up);
    assert_eq!(
        radio.receive(Frame {
            command: 0x8004,
            payload: &[1; 6]
        }),
        Err(Error::UnexpectedDevice)
    );
    assert_eq!(radio.pipe(), Pipe::NeedsStartup);
    assert!(!radio.transmit(|_| panic!()).unwrap());
}

#[test]
fn idle_status_is_negotiated_again_after_every_connection() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        for ack in [&[][..], rf::Handover::ACCEPT, &[]] {
            read(&mut radio, side, &controller(side, 1, &[])).unwrap();
            send(&mut radio, side, |packet| {
                assert_eq!(packet.payload, rf::Handover::OFFER)
            });
            read(&mut radio, side, &controller(side, 2, ack)).unwrap();
            send(&mut radio, side, |packet| {
                assert_eq!(packet.payload, released_rows(ack))
            });
            radio
                .receive(Frame {
                    command: 0x4022,
                    payload: &[2],
                })
                .unwrap();
            send(&mut radio, side, |packet| {
                assert_eq!(
                    packet.command,
                    if ack.is_empty() { 41 } else { rf::IDLE_STATUS }
                );
                assert_eq!(packet.payload, [2]);
            });
        }
    }
}

#[test]
fn only_awake_restarts_hold_the_frame_across_clock_wrap() {
    for side in [Side::Left, Side::Right] {
        for command in [None, Some(3), Some(4)] {
            let mut half = radio_startup::paired(side);
            let mut radio = connected(&mut half, side);
            read(&mut radio, side, &controller(side, 1, &[])).unwrap();
            send(&mut radio, side, |p| assert_eq!(p.command, 2));
            read(&mut radio, side, &controller(side, 2, &[])).unwrap();
            radio.advance(u32::MAX - 50, false, || [0; 5]);
            read(&mut radio, side, &controller(side, 20, &[128, 128, 0, 0])).unwrap();
            assert!(radio.repaint().is_some());
            if let Some(cmd) = command {
                read(&mut radio, side, &controller(side, cmd, &[])).unwrap();
                assert!(radio.repaint().is_some());
            }
            radio
                .receive(Frame {
                    command: 0x4001,
                    payload: &[],
                })
                .unwrap();
            if command.is_none() {
                radio.advance(98, false, || [0; 5]);
                assert!(radio.repaint().is_none());
                radio.advance(99, false, || [0; 5]);
            }
            assert!(radio.repaint().is_some());
        }
    }
}

#[test]
fn pending_rf_ack_cannot_hide_a_provider_change() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 10));
        let receive = |radio: &mut Radio<'_>, command, payload: &[u8]| {
            radio.receive(Frame { command, payload }).unwrap();
        };
        receive(&mut radio, 0x4025, &[1]);
        receive(&mut radio, 0x4022, &[0]);
        assert_eq!(radio.battery_request(0).unwrap().command, 0x21);
        receive(&mut radio, 0x4021, &3900_u16.to_le_bytes());
        submit(&mut radio, side, |p| {
            assert_eq!((p.command, p.payload), (40, &[64, 60, 15][..]));
        });
        receive(&mut radio, 0x4025, &[2]);
        receive(&mut radio, 0x8021, &3900_u16.to_le_bytes());
        receive(&mut radio, 0x8002, &[0, 0]);
        read(&mut radio, side, &controller(side, 40, &[])).unwrap();
        send(&mut radio, side, |p| {
            assert_eq!(
                (p.command, p.payload),
                (40, &[dygma_protocol::BATTERY_UNAVAILABLE, 0, 0][..])
            );
        });
        receive(&mut radio, 0x4021, &3800_u16.to_le_bytes());
        send(&mut radio, side, |p| {
            assert_eq!((p.command, p.payload), (40, &[40, 216, 14][..]));
        });
    }
}

#[test]
fn only_the_matching_startup_version_can_finish_the_last_query() {
    enum Outcome {
        WrongAddress,
        WrongVersion,
        Cable,
        Recovered,
    }
    use Outcome::*;
    for side in [Side::Left, Side::Right] {
        for outcome in [WrongAddress, WrongVersion, Cable, Recovered] {
            let mut half = radio_startup::paired(side);
            let mut radio = held_during_sync(&mut half, side, 0);
            for t in 6..=55 {
                radio.advance(t, false, || [0; 5]);
            }
            assert!(radio.transmit(|q| q.command == 4).unwrap());
            radio.advance(105, false, || [0; 5]);
            assert!(radio.transmit(|q| q.command == 5).unwrap());
            let reply = |command, payload| Frame { command, payload };
            radio.receive(DRAINED).unwrap();
            radio.receive(reply(0x8002, &[1, 0])).unwrap();
            radio.receive(reply(0x8004, &[42; 6])).unwrap();
            assert_eq!(
                radio.receive(reply(0x8005, &[0; 7])),
                Err(Error::InvalidLength)
            );
            assert!(!radio.transmit(|_| panic!()).unwrap());
            match outcome {
                WrongAddress | WrongVersion => {
                    let wrong = if matches!(outcome, WrongAddress) {
                        reply(0x8004, &[1; 6])
                    } else {
                        reply(0x8005, &[1; 8])
                    };
                    assert_eq!(radio.receive(wrong), Err(Error::UnexpectedDevice));
                    assert_eq!(radio.pipe(), Pipe::NeedsStartup);
                }
                Cable => {
                    radio.cable();
                    radio.receive(reply(0x8005, &[0; 8])).unwrap();
                    assert!(!radio.transmit(|_| panic!()).unwrap());
                    radio.resume(110).unwrap();
                    assert_eq!(radio.pipe(), Pipe::Up);
                }
                Recovered => {
                    radio.advance(128, false, || [0; 5]);
                    assert_eq!(radio.wake(128, true).in_ms, Some(1));
                    radio.receive(reply(0x8005, &[0; 8])).unwrap();
                    read_request(&mut radio, side);
                    radio.receive(incoming(side, &[])).unwrap();
                    send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
                    assert_eq!(radio.pipe(), Pipe::Up);
                }
            }
        }
    }
}

#[test]
fn a_full_version_queue_allows_only_one_final_status() {
    const FULL: Frame = Frame {
        command: 0x8002,
        payload: &[1, 0],
    };
    const VERSION: Frame = Frame {
        command: 0x8005,
        payload: &[0; 8],
    };
    for side in [Side::Left, Side::Right] {
        for base in [0u32, u32::MAX - 110] {
            for recover in [true, false] {
                let tick = |t| base.wrapping_add(t);
                let mut half = radio_startup::paired(side);
                let mut radio = held_during_sync(&mut half, side, base);
                for t in 6..=55 {
                    radio.advance(tick(t), false, || [0; 5]);
                }
                assert!(radio.transmit(|q| q.command == 4).unwrap());
                radio.advance(tick(105), false, || [0; 5]);
                assert!(radio.transmit(|q| q.command == 5).unwrap());
                radio.receive(FULL).unwrap();
                radio.advance(tick(128), false, || [0; 5]);
                radio.receive(FULL).unwrap();
                assert_eq!(radio.wake(tick(128), true).in_ms, Some(1));
                radio.advance(tick(129), false, || [0; 5]);
                assert!(!radio.transmit(|_| false).unwrap());
                radio.receive(DRAINED).unwrap();
                drain_request(&mut radio);
                radio.receive(VERSION).unwrap();
                radio
                    .receive(Frame {
                        command: 0x8004,
                        payload: &[42; 6],
                    })
                    .unwrap();
                radio.advance(tick(136), false, || [0; 5]);
                assert!(!radio.transmit(|_| panic!()).unwrap());
                if recover {
                    radio.receive(DRAINED).unwrap();
                    read_request(&mut radio, side);
                    radio.receive(incoming(side, &[])).unwrap();
                    send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
                    assert_eq!(radio.pipe(), Pipe::Up);
                } else {
                    radio.receive(FULL).unwrap();
                    radio.advance(tick(137), false, || [0; 5]);
                    assert_eq!(radio.pipe(), Pipe::Releasing);
                    radio.receive(DRAINED).unwrap();
                    send(&mut radio, side, |p| assert_eq!(p.payload, [0; 5]));
                    assert_eq!(radio.pipe(), Pipe::NeedsStartup);
                    assert!(!radio.transmit(|_| panic!()).unwrap());
                }
            }
        }
    }
}

#[test]
fn refresh_during_battery_expiry_still_clears_both_readings() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 10));
        radio.battery_request(0);
        radio
            .receive(Frame {
                command: 0x4022,
                payload: &[0],
            })
            .unwrap();
        radio
            .receive(Frame {
                command: 0x4021,
                payload: &3800_u16.to_le_bytes(),
            })
            .unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 40));
        send(&mut radio, side, |p| assert_eq!(p.command, 41));
        radio.advance(3000, false, || [0; 5]);
        for cmd in [40, 41] {
            read(&mut radio, side, &controller(side, cmd, &[])).unwrap();
        }
        for cmd in [40, 41] {
            send(&mut radio, side, |p| {
                assert_eq!(
                    (p.command, p.payload),
                    (
                        cmd,
                        &[dygma_protocol::BATTERY_UNAVAILABLE, 0, 0]
                            [..if cmd == 40 { 3 } else { 1 }]
                    )
                );
            });
        }
    }
}

#[test]
fn delayed_battery_replies_leave_the_latest_radio_events_queued() {
    for side in [Side::Left, Side::Right] {
        let mut half = radio_startup::paired(side);
        let mut radio = connected(&mut half, side);
        read(&mut radio, side, &controller(side, 1, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 2));
        read(&mut radio, side, &controller(side, 2, &[])).unwrap();
        send(&mut radio, side, |p| assert_eq!(p.command, 10));
        for (now, command, event, reply) in [
            (0, 0x25, &[2][..], &[1][..]),
            (1, 0x22, &[0], &[2]),
            (2, 0x21, &3900u16.to_le_bytes(), &3000u16.to_le_bytes()),
        ] {
            assert_eq!(radio.battery_request(now).unwrap().command, command);
            for (flag, payload) in [(0x4000, event), (0x8000, reply)] {
                radio
                    .receive(Frame {
                        command: flag | command,
                        payload,
                    })
                    .unwrap();
            }
        }
        for (cmd, value) in [(40, &[64, 60, 15][..]), (41, &[0][..])] {
            send(&mut radio, side, |p| {
                assert_eq!((p.command, p.payload), (cmd, value))
            });
        }
        assert!(radio.battery_request(1000).is_none());
    }
}
