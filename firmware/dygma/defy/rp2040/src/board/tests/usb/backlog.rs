use super::*;
use dygma_neuron_wireless::connection::rf::PIPE_CAPACITY;
use dygma_protocol::{
    Packet,
    rf::{self, Receive},
};

pub(super) fn enqueue(pair: &mut Pair, side: Side, packet: Packet<'_>) -> bool {
    let mut buf = [0; MAX_RF_SIZE];
    let bytes = packet.write_rf(&mut buf).unwrap();
    let (rx, _) = pair
        .pipe(side)
        .gateway([bytes, &[]], MAX_RF_SIZE + 1, 0, |_| panic!())
        .unwrap();
    if rx == Receive::Blocked {
        return false;
    }
    assert_eq!(rx, Receive::Accepted(bytes.len()));
    true
}

fn sample(side: Side) -> Packet<'static> {
    Packet {
        device: rf::side_device(side),
        command: 40,
        more: false,
        payload: &[75],
    }
}

pub(super) fn fill(pair: &mut Pair, side: Side) {
    for i in 0..=PIPE_CAPACITY {
        let packet = if i % 2 == 0 {
            sample(side)
        } else {
            Packet {
                command: 41,
                payload: &[0],
                ..sample(side)
            }
        };
        assert_eq!(enqueue(pair, side, packet), i < PIPE_CAPACITY);
    }
}

#[test]
fn priority_never_overtakes_a_key_or_an_interrupted_telemetry_stream() {
    for side in SIDES {
        let level = sample(side);
        let up = Packet {
            command: dygma_protocol::HAS_KEYS,
            payload: &[],
            ..level
        };
        let barriers = [
            up,
            Packet {
                command: rf::IDLE_STATUS,
                payload: &[8],
                ..level
            },
            Packet {
                command: CONNECTED,
                payload: &[],
                ..level
            },
            Packet {
                more: true,
                ..level
            },
            Packet {
                device: rf::NEURON,
                ..level
            },
            Packet {
                payload: &[],
                ..level
            },
            Packet {
                command: 41,
                payload: &[0, 1],
                ..level
            },
        ];
        for barrier in barriers {
            session(
                0,
                crate::coprocessor::MAX_FRAME,
                |_| {},
                |_, rig, poll| {
                    for now in START_MS..180 {
                        rig.tick(now, 0, [[0; 5]; 2]);
                        poll();
                    }
                    rig.connected(0);
                    for packet in [level, barrier, up] {
                        assert!(enqueue(&mut rig.pair, side, packet));
                    }
                    if barrier == up {
                        rig.tick(180, 0, [[0; 5]; 2]);
                        poll();
                    }
                    let count = rig.pair.drain_telemetry(rig.events, 1);
                    assert_eq!(count[usize::from(side == Side::Right)], 1, "{barrier:?}");
                },
            );
        }
    }
}

const EDGES: [u32; 6] = [180, 200, 206, 216, 222, 240];

#[test]
fn negotiated_taps_keep_their_order_past_full_telemetry_and_stalled_usb() {
    for (delay, fragment) in REPLIES {
        for tap in 0..2 {
            for mask in 1..4 {
                for edge in EDGES {
                    for unblock in [0, 220, 260, 410] {
                        session(
                            delay,
                            fragment,
                            |_| {},
                            |io, rig, poll| {
                                taps(io, rig, poll, tap, mask, edge + 4, unblock);
                            },
                        );
                    }
                }
            }
        }
    }
}

fn taps(
    io: &Io,
    rig: &mut Rig<'_>,
    poll: &mut dyn FnMut(),
    tap: usize,
    mask: u8,
    fill_at: u32,
    unblock: u32,
) {
    let mut reports = Vec::new();
    if unblock != 0 {
        io.limit_in(0x81, 0);
    }
    let [hold, first, up, second, release, end] = EDGES;
    for now in START_MS..430 {
        if now == fill_at {
            rig.connected(0);
            rig.samples = [0; 2];
            for (i, side) in SIDES.into_iter().enumerate() {
                if mask & (1 << i) != 0 {
                    fill(&mut rig.pair, side);
                }
            }
        }
        let mut rows = [[0; 5]; 2];
        if (hold..end).contains(&now) {
            rows[1 - tap] = DOWN[1 - tap];
        }
        if (first..up).contains(&now) || (second..release).contains(&now) {
            rows[tap] = DOWN[tap];
        }
        rig.tick(now, 0, rows);
        if now == unblock {
            io.limit_in(0x81, 8);
        }
        poll();
        keyboard_reports(io, now, &mut reports);
    }
    rig.connected(0);
    for (i, count) in rig.samples.iter().enumerate() {
        assert_eq!(
            *count,
            if mask & (1 << i) != 0 {
                PIPE_CAPACITY
            } else {
                0
            }
        );
    }
    let held = if tap == 1 { (1, 0) } else { (0, 8) };
    let expected = [held, (1, 8), held, (1, 8), held, (0, 0)];
    assert_eq!(
        reports.len(),
        6,
        "tap {tap} mask {mask} fill {fill_at} unblock {unblock} {reports:?}"
    );
    for ((&(at, m, k), state), edge) in reports.iter().zip(expected).zip(EDGES) {
        assert_eq!((m, k), state, "{reports:?}");
        assert!(
            ((edge + 4).max(unblock)..=(edge + 5).max(unblock)).contains(&at),
            "tap {tap} mask {mask} fill {fill_at} unblock {unblock} {reports:?}"
        );
    }
}

#[test]
fn battery_retries_stop_on_batched_level_or_cable_return() {
    for side in SIDES {
        for level in [Some(75), Some(dygma_protocol::BATTERY_UNAVAILABLE), None] {
            for (unplug, cancel, sent) in [
                (500, 560, 0),
                (500, 800, 1),
                (START_MS, 500, 0),
                (START_MS, 1400, 1),
            ] {
                check_retry_cancel(side, level, unplug, cancel, sent);
            }
        }
    }
}

fn check_retry_cancel(side: Side, level: Option<u8>, unplug: u32, cancel: u32, sent: usize) {
    let i = usize::from(side == Side::Right);
    session(
        100,
        11,
        |_| {},
        |_, rig, poll| {
            for now in START_MS..3000 {
                if now == unplug {
                    rig.hands[i].bus().drop_levels = sent + 1;
                }
                if now == cancel {
                    rig.connected(0);
                    if let Some(value) = level {
                        let packet = Packet {
                            payload: &[value],
                            ..sample(side)
                        };
                        assert!(enqueue(&mut rig.pair, side, packet));
                        assert_eq!(rig.pair.drain_telemetry(rig.events, 1)[i], 1);
                    }
                }
                let wired = now < unplug || (level.is_none() && now >= cancel);
                rig.tick(now, if wired { 1 << i } else { 0 }, [[0; 5]; 2]);
                poll();
            }
            let t = rig.events.registration_telemetry();
            let expected = match level {
                None => Some(64),
                Some(dygma_protocol::BATTERY_UNAVAILABLE) => None,
                other => other,
            };
            assert_eq!([t.left.level, t.right.level][i], expected);
            assert_eq!(rig.hands[i].bus().level_requests.len(), sent);
        },
    );
}

#[test]
fn subscribing_after_both_rf_updates_are_lost_refreshes_the_percentage_once() {
    use config_protocol::{Assembler, Event, MAX_MESSAGE, Request, decode, encode, frames};
    session(
        100,
        11,
        |_| {},
        |io, rig, poll| {
            for hand in &mut rig.hands {
                hand.bus().voltage = Some(3995);
            }
            let mut assembler = Assembler::<MAX_MESSAGE>::default();
            let mut voltage = None;
            for now in START_MS..48_000 {
                if now == 4000 {
                    rig.hands[1].bus().voltage = Some(3994);
                }
                if now == 10_000 {
                    let t = rig.events.registration_telemetry();
                    assert_eq!(t.millivolts(), [3995, 3994]);
                    assert_eq!(t.right.level, Some(100));
                    rig.hands[1].bus().drop_levels = 2;
                }
                if now == 45_000 {
                    assert_eq!(rig.hands[1].bus().drop_levels, 0);
                    assert_eq!(rig.events.registration_telemetry().right.level, Some(100));
                    let mut buf = [0; MAX_MESSAGE];
                    let watch = encode(&Request::WatchTelemetry { on: true }, &mut buf).unwrap();
                    for frame in frames(1, false, watch) {
                        io.send(0x01, &frame);
                    }
                }
                rig.tick(now, 0, [[0; 5]; 2]);
                poll();
                while let Some(frame) = io.recv(0x82) {
                    if let Some(m) = assembler.push(&frame).unwrap()
                        && m.event
                        && let Some(Event::Voltage(readings)) = decode(m.bytes)
                    {
                        voltage = Some(readings);
                    }
                }
            }
            let subscribed = keyboards::BOARD.features.battery;
            assert_eq!(voltage, subscribed.then_some([3995, 3994]));
            let t = rig.events.registration_telemetry();
            assert_eq!(
                [t.left.level, t.right.level],
                [Some(100), Some(if subscribed { 99 } else { 100 })]
            );
            for hand in &mut rig.hands {
                assert_eq!(hand.bus().level_requests.len(), usize::from(subscribed));
            }
        },
    );
}

#[test]
fn a_lost_battery_change_recovers_without_polling_the_half() {
    session(
        100,
        11,
        |_| {},
        |_, rig, poll| {
            for now in START_MS..45_000 {
                if now == START_MS {
                    for hand in &mut rig.hands {
                        hand.bus().voltage = Some(3995);
                    }
                }
                if now == 4000 {
                    let t = rig.events.registration_telemetry();
                    assert_eq!([t.left.level, t.right.level], [Some(100); 2]);
                    for hand in &mut rig.hands {
                        hand.bus().voltage = Some(3994);
                    }
                }
                if now == 10_000 {
                    assert_eq!(rig.events.registration_telemetry().millivolts(), [3994; 2]);
                    rig.hands[1].bus().drop_levels = 1;
                    rig.samples = [0; 2];
                }
                rig.tick(now, 0, [[0; 5]; 2]);
                poll();
            }
            rig.connected(0);
            let t = rig.events.registration_telemetry();
            assert_eq!([t.left.level, t.right.level], [Some(99); 2]);
            assert_eq!(rig.samples, [2, 1]);
            for hand in &mut rig.hands {
                assert!(hand.bus().level_requests.is_empty());
            }
        },
    );
}
