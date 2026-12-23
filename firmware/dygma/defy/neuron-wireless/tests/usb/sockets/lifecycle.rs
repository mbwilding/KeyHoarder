use super::{Bridge, Half, Master, POLL, typing};
use crate::{Event, Events, MockDriver, Usb, configure, drain, released};
use dygma_protocol::{HAS_KEYS, Side};
use dygma_split_link::wired::Port;
use embassy_futures::join::join;
use std::{cell::Cell, pin::pin};

const UP: &[u8] = &[0; 5];
const KEYS: [&[u8]; 2] = [&[0, 4, 0, 0, 0], &[0, 0, 0, 0, 1]];
const HELD: [(u8, u8); 2] = [(0, 8), (1, 0)];
const SIDES: [Side; 2] = [Side::Right, Side::Left];

fn master<'a>(halves: &'a [Half; 2], port: Port, poll: &'a mut dyn FnMut()) -> Master<'a> {
    Master {
        port,
        half: &halves[port.index()],
        poll,
    }
}

#[test]
fn either_socket_types_alone_then_recovers_a_chord_across_hotplug_and_suspend() {
    for (first, second) in [(Port::One, Port::Two), (Port::Two, Port::One)] {
        for wiring in [[Port::One, Port::Two], [Port::Two, Port::One]] {
            exercise(first, second, wiring);
        }
    }
}

fn exercise(first: Port, second: Port, wiring: [Port; 2]) {
    let socket = |port: Port| wiring[port.index()];
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([0; 2], &events, &io);
    let bridge = Bridge::new(&events);
    let halves = [Half::default(), Half::default()];
    let ms = Cell::new(0);
    let mut settings = crate::shortcut_settings();
    let mut runtime = pin!(join(
        bridge.run(
            &halves[wiring[0].index()],
            &halves[wiring[1].index()],
            || ms.get()
        ),
        device.run_with(driver, &mut settings)
    ));
    let mut poll = || drain(runtime.as_mut());
    configure(&io, &mut poll);

    let mut solo = [false; 2];
    solo[socket(first).index()] = true;
    bridge.tick(ms.get(), solo);
    let mut one = master(&halves, first, &mut poll);
    assert_eq!(one.clock(&POLL), [2, 0x82]);
    assert_eq!(one.handshake(), [1, 0, 0, 0]);
    assert_eq!(bridge.connected(socket(first)), Some(SIDES[first.index()]));
    assert_eq!(bridge.connected(socket(second)), None);

    let down = KEYS[first.index()];
    for time in 1..=16 {
        ms.set(time);
        one.send_slots(HAS_KEYS, &[down, UP, down, UP]);
        typing::reports(&io, one.poll, &[HELD[first.index()], (0, 0)].repeat(2));
    }
    one.send(HAS_KEYS, down);
    typing::reports(&io, one.poll, &[HELD[first.index()]]);

    ms.set(21);
    bridge.tick(ms.get(), [true; 2]);
    let mut other = master(&halves, second, &mut poll);
    assert_eq!(other.clock(&POLL), [2, 0x82]);
    assert_eq!(other.handshake(), [1, 0, 1, 0]);
    other.send(HAS_KEYS, KEYS[second.index()]);
    typing::reports(&io, other.poll, &[(1, 8)]);

    for time in (121..1016).step_by(100) {
        ms.set(time);
        other.clock(&POLL);
    }
    ms.set(1016);
    bridge.tick(ms.get(), solo.map(|high| !high));
    assert_eq!(bridge.connected(socket(first)), None);
    assert_eq!(
        bridge.connected(socket(second)),
        Some(SIDES[second.index()])
    );
    typing::reports(&io, other.poll, &[HELD[second.index()]]);
    other.clock(&POLL);
    assert_eq!(other.read(52, true), [1, 0, 0, 0]);

    ms.set(1100);
    bridge.tick(ms.get(), [true; 2]);
    let mut returning = master(&halves, first, &mut poll);
    returning.clock(&POLL);
    assert_eq!(returning.handshake(), [1, 0, 1, 0]);
    returning.send(HAS_KEYS, down);
    typing::reports(&io, returning.poll, &[(1, 8)]);

    io.event(Event::Suspend);
    poll();
    bridge.tick(ms.get(), [true; 2]);
    let mut remaining = master(&halves, second, &mut poll);
    remaining.clock(&POLL);
    remaining.read(51, true);
    assert_eq!(remaining.read(52, true), [0, 0, 1, 0]);
    remaining.send_slots(HAS_KEYS, &[UP, KEYS[second.index()], UP]);
    typing::reports(&io, remaining.poll, &[]);
    io.event(Event::Resume);
    poll();
    released(&io);
    bridge.tick(ms.get(), [true; 2]);
    typing::reports(&io, &mut poll, &[HELD[first.index()]]);
    let mut awake = master(&halves, first, &mut poll);
    awake.clock(&POLL);
    assert_eq!(awake.read(52, true), [1, 0, 1, 0]);
    awake.send(HAS_KEYS, UP);
    typing::reports(&io, awake.poll, &[(0, 0)]);
}

#[test]
fn startup_busy_recovers_a_lost_grant_without_disturbing_the_other_socket() {
    for (waiting, active) in [(Port::One, Port::Two), (Port::Two, Port::One)] {
        let driver = MockDriver::default();
        let io = driver.io();
        let events = Events::new();
        let mut device = Usb::new([0; 2], &events, &io);
        let bridge = Bridge::new(&events);
        let halves = [Half::default(), Half::default()];
        let ms = Cell::new(0);
        let mut settings = crate::shortcut_settings();
        let mut runtime = pin!(join(
            bridge.run(&halves[0], &halves[1], || ms.get()),
            device.run_with(driver, &mut settings)
        ));
        let mut poll = || drain(runtime.as_mut());
        configure(&io, &mut poll);
        bridge.tick(0, [true; 2]);
        let mut other = master(&halves, active, &mut poll);
        other.handshake();
        other.send(HAS_KEYS, KEYS[active.index()]);
        typing::reports(&io, other.poll, &[HELD[active.index()]]);

        let mut half = master(&halves, waiting, &mut poll);
        for status in [0x82, 0x82, 0x82, 0x84, 0x82] {
            assert_eq!(half.clock(&POLL), [2, status]);
        }
        half.send(HAS_KEYS, KEYS[waiting.index()]);
        half.read(1, false);
        half.send(1, &[]);
        assert_eq!(io.recv(0x81), None);
        ms.set(100);
        half.clock(&POLL);
        half.read(1, false);
        half.send(2, &[]);
        half.read(2, true);
        half.read(51, true);
        assert_eq!(half.read(52, true), [1, 0, 1, 0]);
        half.send(HAS_KEYS, KEYS[waiting.index()]);
        typing::reports(&io, half.poll, &[(1, 8)]);
        half.send(HAS_KEYS, UP);
        typing::reports(&io, half.poll, &[HELD[active.index()]]);
        master(&halves, active, &mut poll).send(HAS_KEYS, UP);
        typing::reports(&io, &mut poll, &[(0, 0)]);
    }
}
