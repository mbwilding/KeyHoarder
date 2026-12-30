use super::*;
use crate::sockets::lighting_wired::{check_layer, color, upload_colors};
use dygma_split_link::half_lighting::Update::{self, *};
use dygma_split_link::wired::Port;

fn stream(retry: bool) -> Vec<Update> {
    let mut frames = Vec::new();
    if retry {
        frames.extend((0..10).map(Keys));
    }
    frames.extend((0..3).map(Palette));
    if !retry {
        frames.extend((0..10).map(Keys));
    }
    frames.extend((0..10).map(Underglow));
    if retry {
        frames.push(Brightness);
    }
    frames.push(Mode);
    frames
}

fn drain(pair: &mut Pair, events: &Events, updates: impl IntoIterator<Item = Update>) {
    for update in updates {
        assert_eq!(pair.poll_lighting(events), [Some(update); 2]);
        for hand in SIDES {
            read(pair, hand, update);
        }
    }
}

fn read(pair: &mut Pair, side: Side, expected: Update) {
    let (_, tx) = pair
        .pipe(side)
        .gateway([&[], &[]], 64, MAX_RF_SIZE, |bytes| {
            let (p, rest) = Packet::from_rf(bytes).unwrap();
            assert!(rest.is_empty());
            assert_eq!((p.device, p.more), (6, false));
            match expected {
                Palette(i) => {
                    assert_eq!((p.command, p.payload[0]), (23, i * 6));
                    let first = i * 24 + 1;
                    assert_eq!(
                        &p.payload[1..],
                        (first..=(first + 23).min(64)).collect::<Vec<_>>()
                    );
                }
                Keys(layer) | Underglow(layer) => {
                    assert_eq!(p.command, if matches!(expected, Keys(_)) { 24 } else { 25 });
                    check_layer(
                        p.payload,
                        if side == Left { Port::Two } else { Port::One },
                        p.command,
                        layer.into(),
                        color,
                    );
                }
                Brightness => assert_eq!((p.command, p.payload), (20, &[128, 128, 0, 1][..])),
                Mode => {
                    assert_eq!(p.command, 21);
                    assert_eq!(p.payload[..4], 0x244792f5u32.to_le_bytes());
                    assert_eq!(p.payload[8], 0);
                    assert_eq!(p.payload.len(), 10);
                }
                Bluetooth => assert_eq!(
                    (p.command, p.payload.len()),
                    (dygma_protocol::bluetooth_lights::COMMAND, 18)
                ),
                Sleep => panic!("unexpected sleep"),
            }
        })
        .unwrap();
    assert_eq!(tx, Transmit::Submitted(()));
}

#[test]
fn a_blocked_stream_preserves_each_palette_byte_while_the_partner_retries() {
    for blocked in SIDES {
        session(|io, events, poll| {
            upload_colors(io, poll);
            let mut pair = Pair::default();
            connect(&mut pair, events);
            let other = if blocked == Left { Right } else { Left };
            let startup = stream(false);
            assert_eq!(pair.poll_lighting(events), [Some(Palette(0)); 2]);
            for (index, update) in startup.iter().copied().enumerate() {
                if index != 0 {
                    assert_eq!(
                        pair.poll_lighting(events),
                        SIDES.map(|s| (s == other).then_some(update))
                    );
                }
                read(&mut pair, other, update);
                let (_, tx) = pair
                    .pipe(blocked)
                    .gateway([&[], &[]], 64, 0, |_| panic!())
                    .unwrap();
                assert_eq!(tx, Transmit::Blocked);
            }
            for i in 0..2 {
                gateway(&mut pair, other, &frame(other, 28, &[]), None);
                turn(&mut pair, events, 6 + i);
            }
            for update in stream(true) {
                assert_eq!(
                    pair.poll_lighting(events),
                    SIDES.map(|s| (s == other).then_some(update))
                );
                read(&mut pair, other, update);
            }
            for (index, update) in startup.into_iter().enumerate() {
                if index != 0 {
                    assert_eq!(
                        pair.poll_lighting(events),
                        SIDES.map(|s| (s == blocked).then_some(update))
                    );
                }
                read(&mut pair, blocked, update);
            }
            assert_eq!(pair.poll_lighting(events), [None; 2]);
        });
    }
}

#[test]
fn reading_the_same_display_over_spi_and_rf_keeps_independent_dirty_flags() {
    use crate::typing;
    use dygma_neuron_wireless::bridge::Bridge;
    for radio_first in [true, false] {
        session(|io, events, poll| {
            let bridge = Bridge::new(events);
            let port = Port::Two;
            bridge.tick(0, [false, true]);
            typing::connect(&bridge, port, 0);
            let mut pair = Pair::default();
            connect(&mut pair, events);
            for command in [23; 3]
                .into_iter()
                .chain([24; 10])
                .chain([25; 10])
                .chain([20, 21])
            {
                typing::read(&bridge, port, 1, command);
            }
            for _ in 0..26 {
                if pair.poll_lighting(events) == [None; 2] {
                    break;
                }
                for side in SIDES {
                    let (_, tx) = pair
                        .pipe(side)
                        .gateway([&[], &[]], 64, MAX_RF_SIZE, |_| ())
                        .unwrap();
                    assert_eq!(tx, Transmit::Submitted(()));
                }
            }
            assert_eq!(pair.poll_lighting(events), [None; 2]);
            upload_colors(io, poll);
            for update in stream(false) {
                let wired = || {
                    let command = match update {
                        Palette(_) => 23,
                        Keys(_) => 24,
                        Underglow(_) => 25,
                        Mode => 21,
                        _ => unreachable!(),
                    };
                    let payload = typing::read(&bridge, port, 2, command);
                    if let Keys(layer) | Underglow(layer) = update {
                        check_layer(&payload, port, command, layer.into(), color);
                    }
                };
                if !radio_first {
                    wired();
                }
                assert_eq!(pair.poll_lighting(events), [Some(update); 2]);
                for side in SIDES {
                    read(&mut pair, side, update);
                }
                if radio_first {
                    wired();
                }
            }
            assert_eq!(pair.poll_lighting(events), [None; 2]);
        });
    }
}

#[test]
fn idle_sleep_and_key_wake_cancel_a_blocked_hands_pending_request() {
    use dygma_neuron_wireless::bridge::Bridge;
    for blocked in [None, Some(Left), Some(Right)] {
        session(|io, events, poll| {
            let bridge = Bridge::new(events);
            upload_colors(io, poll);
            let mut pair = Pair::default();
            connect(&mut pair, events);
            drain(&mut pair, events, stream(false));
            for line in [
                "lighting.wireless.idle_timeout_s 1\n",
                "power.sleep_enabled 1\n",
                "power.sleep_delay_s 1\n",
            ] {
                crate::request(io, poll, line);
            }
            bridge.tick(1000, [false; 2]);
            assert_eq!(pair.poll_lighting(events), [None; 2]);
            bridge.tick(1001, [false; 2]);
            assert_eq!(pair.poll_lighting(events), [Some(Brightness); 2]);
            for side in SIDES {
                if blocked != Some(side) {
                    outgoing(&mut pair, side, 20, &[0, 0, 0, 1], false);
                }
            }
            bridge.tick(2001, [false; 2]);
            assert_eq!(pair.poll_lighting(events), [None; 2]);
            bridge.tick(2002, [false; 2]);
            assert_eq!(
                pair.poll_lighting(events),
                SIDES.map(|s| (Some(s) != blocked).then_some(Sleep))
            );
            for side in SIDES {
                if blocked != Some(side) {
                    gateway(&mut pair, side, &[], Some(4));
                }
            }
            assert_eq!(pair.poll_lighting(events), [None; 2]);
            let (side, keys, held) = if blocked == Some(Right) {
                (Left, CTRL, (1, 0))
            } else {
                (Right, P, (0, 8))
            };
            gateway(&mut pair, side, &frame(side, HAS_KEYS, keys), None);
            turn(&mut pair, events, 2_003_000);
            reports(io, poll, &[held]);
            if let Some(side) = blocked {
                outgoing(&mut pair, side, 20, &[0, 0, 0, 1], false);
            }
            drain(&mut pair, events, [Brightness, Mode]);
            assert_eq!(pair.poll_lighting(events), [None; 2]);
        });
    }
}

#[test]
fn only_a_fresh_rf_connection_restarts_the_idle_clock() {
    use dygma_neuron_wireless::bridge::Bridge;
    for side in SIDES {
        session(|io, events, poll| {
            let bridge = Bridge::new(events);
            upload_colors(io, poll);
            crate::request(io, poll, "lighting.wireless.idle_timeout_s 1\n");
            bridge.tick(1001, [false; 2]);
            let mut pair = Pair::default();
            connect_at(&mut pair, events, 1, 1_100_000);
            drain(&mut pair, events, stream(false));
            bridge.tick(2100, [false; 2]);
            assert_eq!(pair.poll_lighting(events), [None; 2]);
            bridge.tick(2101, [false; 2]);
            assert_eq!(pair.poll_lighting(events), [Some(Brightness); 2]);
            for hand in SIDES {
                outgoing(&mut pair, hand, 20, &[0, 0, 0, 1], false);
            }
            gateway(&mut pair, side, &frame(side, 2, &[]), None);
            turn(&mut pair, events, 2_102_000);
            for hand in SIDES {
                for cmd in [51, 52, 20] {
                    gateway(&mut pair, hand, &[], Some(cmd));
                }
                if hand == side {
                    gateway(&mut pair, hand, &[], Some(42));
                }
            }
            for update in stream(false) {
                let expected = SIDES.map(|s| {
                    if s == side {
                        Some(update)
                    } else {
                        (update == Palette(0)).then_some(Mode)
                    }
                });
                assert_eq!(pair.poll_lighting(events), expected);
                for (hand, frame) in SIDES.into_iter().zip(expected) {
                    if let Some(frame) = frame {
                        read(&mut pair, hand, frame);
                    }
                }
            }
            bridge.tick(2103, [false; 2]);
            assert_eq!(pair.poll_lighting(events), [Some(Brightness); 2]);
            for hand in SIDES {
                outgoing(&mut pair, hand, 20, &[0, 0, 0, 1], false);
            }
        });
    }
}

#[test]
fn wake_between_queueing_and_submission_preserves_following_edits() {
    use dygma_neuron_wireless::bridge::Bridge;
    for release in [Release::Stock, Release::OnDetach, Release::LatchedLoss] {
        for blocked in SIDES {
            session(|io, events, poll| {
                let bridge = Bridge::new(events);
                upload_colors(io, poll);
                let mut pair = Pair::new(release);
                connect(&mut pair, events);
                drain(&mut pair, events, stream(false));
                for line in [
                    "lighting.wireless.idle_timeout_s 1\n",
                    "power.sleep_enabled 1\n",
                    "power.sleep_delay_s 0\n",
                ] {
                    crate::request(io, poll, line);
                }
                bridge.tick(1001, [false; 2]);
                assert_eq!(pair.poll_lighting(events), [Some(Brightness); 2]);
                for side in SIDES {
                    outgoing(&mut pair, side, 20, &[0, 0, 0, 1], false);
                }
                bridge.tick(1002, [false; 2]);
                assert_eq!(pair.poll_lighting(events), [Some(Sleep); 2]);
                let (other, keys, held) = if blocked == Right {
                    (Left, CTRL, (1, 0))
                } else {
                    (Right, P, (0, 8))
                };
                gateway(&mut pair, other, &[], Some(4));
                let (_, tx) = pair
                    .pipe(blocked)
                    .gateway([&[], &[]], 64, 0, |_| panic!())
                    .unwrap();
                assert_eq!(tx, Transmit::Blocked);
                crate::request(io, poll, "hardware.keyscanInterval 97\n");
                gateway(&mut pair, other, &frame(other, HAS_KEYS, keys), None);
                turn(&mut pair, events, 1_003_000);
                reports(io, poll, &[held]);
                if release != Release::LatchedLoss {
                    gateway(&mut pair, blocked, &[], Some(4));
                }
                for side in SIDES {
                    outgoing(&mut pair, side, 11, &[97], false);
                }
                drain(&mut pair, events, [Brightness, Mode]);
                assert_eq!(pair.poll_lighting(events), [None; 2]);
            });
        }
    }
}

#[test]
fn full_queue_retries_only_the_missing_brightness_after_partner_rejoins() {
    for blocked in SIDES {
        session(|io, events, poll| {
            upload_colors(io, poll);
            let mut pair = Pair::new(Release::LatchedLoss);
            connect(&mut pair, events);
            drain(&mut pair, events, stream(false));
            let other = if blocked == Left { Right } else { Left };
            for _ in 0..PIPE_CAPACITY {
                let accepted = pair.send(Packet {
                    command: 6,
                    device: rf::side_device(blocked),
                    more: false,
                    payload: &[],
                });
                assert_eq!(accepted, SIDES.map(|s| Ok(s == blocked)));
            }
            gateway(&mut pair, other, &frame(other, 2, &[]), None);
            turn(&mut pair, events, 6);
            for _ in 0..PIPE_CAPACITY {
                gateway(&mut pair, blocked, &[], Some(6));
            }
            let i = usize::from(blocked == Right);
            assert_eq!(pair.poll_lighting(events)[i], Some(Brightness));
            read(&mut pair, blocked, Brightness);
            assert_eq!(pair.poll_lighting(events)[i], None);
        });
    }
}
