use super::*;
use crate::sockets::lighting_wired::{check_layer, colour, upload_colours};
use defy_core::{
    lighting::Update::{self, *},
    wired::Port,
};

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
                        colour,
                    );
                }
                Brightness => assert_eq!((p.command, p.payload), (20, &[125, 125, 0, 1][..])),
                Mode => assert_eq!(
                    (p.command, p.payload),
                    (21, &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 0, 0][..])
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
            upload_colours(io, poll);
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
    use neuron_wireless::wired::Bridge;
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
            upload_colours(io, poll);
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
                        check_layer(&payload, port, command, layer.into(), colour);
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
