use super::*;
use crate::{
    coprocessor::{Frame, MAX_FRAME, StartupState, spi::Transfer},
    radio::{Pipe, Radio},
};
use std::vec;

mod pairing;

fn wire(command: u16, payload: &[u8]) -> Vec<u8> {
    Frame { command, payload }
        .encode(&mut [0; MAX_FRAME])
        .unwrap()
        .to_vec()
}

impl Model {
    fn expect_radio(&mut self, out: &[u8], reply: &[u8]) {
        self.radio.push_back((out.to_vec(), reply.to_vec()));
    }

    fn expect_read(&mut self, payload: &[u8]) {
        self.expect_radio(&[255; 2], &[2, 0x85]);
        self.expect_radio(&[2, 2], &[2, 0x85]);
        let mut reply = vec![payload.len() as u8 + 2, 3];
        reply.extend_from_slice(payload);
        self.expect_radio(&vec![255; reply.len()], &reply);
    }

    fn expect_write(&mut self, payload: &[u8]) {
        self.expect_radio(&[255; 2], &[2, 0x82]);
        self.expect_radio(&[2, 1], &[2, 0x82]);
        self.expect_radio(&[255; 2], &[2, 0x80]);
        let mut out = vec![payload.len() as u8 + 2, 3];
        out.extend_from_slice(payload);
        self.expect_radio(&out, &[2, 0x80]);
        self.expect_radio(&[255; 2], &[2, 0x83]);
    }
}

fn drain(driver: &mut Driver<Model>) -> Result<(), Error> {
    for _ in 0..5000 {
        if driver.poll()? {
            assert!(driver.matrix.0.regs.selected.is_none());
            assert!(driver.matrix.0.regs.radio.is_empty());
            return Ok(());
        }
    }
    panic!("SPI did not settle");
}

#[test]
fn pending_dma_then_command_then_ready_during_body_preserves_each_select() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    driver.matrix.0.regs.us.set(u32::MAX - 400);
    driver.paint([9; 198]).unwrap();
    let frame = driver.half.battery_request(0).unwrap();
    assert_eq!(frame.command, 0x25);
    assert!(driver.radio.link.send(&frame).unwrap());
    let regs = &mut driver.matrix.0.regs;
    regs.expect_write(&wire(0x25, &[]));
    regs.expect_read(&wire(0x8025, &[2]));
    regs.expect_read(&wire(0x4022, &[1]));
    assert!(!driver.poll().unwrap());
    assert_eq!(driver.matrix.0.regs.selected, Some(19));
    for _ in 0..1500 {
        assert!(!driver.poll().unwrap());
        if matches!(driver.radio.link.transfer(), Transfer::ReadBody(_)) {
            assert_eq!(driver.matrix.0.regs.selected, Some(18));
            driver.radio.link.data_ready();
            driver.radio.link.data_ready();
            break;
        }
    }
    drain(&mut driver).unwrap();
    assert_eq!(driver.half.monitor.status(), Some(1));
    assert_eq!(driver.half.battery_request(1).unwrap().command, 0x22);
    for _ in 0..100 {
        assert!(driver.poll().unwrap());
    }
}

#[test]
fn busy_waits_without_bus_traffic_and_wakes_on_ready() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    driver.matrix.0.regs.expect_radio(&[255; 2], &[2, 0x84]);
    driver.radio.link.data_ready();
    drain(&mut driver).unwrap();
    assert_eq!(driver.radio.link.transfer(), Transfer::Blocked);
    for _ in 0..100 {
        assert!(driver.poll().unwrap());
    }
    driver.matrix.0.regs.expect_read(&wire(0x4022, &[2]));
    driver.radio.link.data_ready();
    drain(&mut driver).unwrap();
    assert_eq!(driver.half.monitor.status(), Some(2));
}

#[test]
fn truncated_write_and_bad_reply_release_the_bus_without_repeating_a_write() {
    for stall in [Some(0), Some(5), None] {
        let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
        let regs = &mut driver.matrix.0.regs;
        regs.us.set(u32::MAX - 100);
        if let Some(cut) = stall {
            let frame = driver.half.battery_request(0).unwrap();
            assert!(driver.radio.link.send(&frame).unwrap());
            regs.expect_write(&wire(0x25, &[]));
            regs.radio.truncate(if cut == 0 { 1 } else { 4 });
            regs.radio.back_mut().unwrap().0.truncate(cut);
            regs.stall = stall;
        } else {
            driver.radio.link.data_ready();
            regs.expect_radio(&[255; 2], &[2, 0x85]);
            regs.expect_radio(&[2, 2], &[2, 0x85]);
            regs.expect_radio(&[255; 2], &[75, 3]);
        }
        assert_eq!(
            drain(&mut driver),
            Err(if stall.is_some() {
                Error::Truncated
            } else {
                Error::InvalidLength
            })
        );
        let regs = &mut driver.matrix.0.regs;
        regs.stall = None;
        assert!(regs.radio.is_empty());
        assert!(regs.selected.is_none());
        assert_eq!(regs.resets, if stall.is_some() { 2 } else { 1 });
        assert_eq!(driver.radio.link.transfer(), Transfer::Idle);
        driver.scan(1).unwrap();
        drain(&mut driver).unwrap();
        assert!(driver.matrix.0.regs.last.is_some());
        driver.paint([55; 198]).unwrap();
        drain(&mut driver).unwrap();
        assert_eq!(driver.matrix.0.regs.frames.last().unwrap()[2..], [55; 198]);
    }
}

#[test]
fn full_radio_reads_interleave_with_both_neuron_sockets_and_layer_repaints() {
    let mut maximum = 0;
    for phase in (0..5000).step_by(50) {
        let (peer, mut boards) = pair();
        for b in &mut boards {
            b.matrix.0.regs.load = Load {
                rearm_us: 120,
                usb_us: 900,
            };
            b.matrix.0.enable_strip(255).unwrap();
        }
        let burst = wire(0x4022, &[1]).repeat(8);
        assert_eq!(burst.len(), MAX_FRAME);
        for tick in (0u32..90_000).step_by(50) {
            let now = tick / 1000;
            peer.borrow_mut().now = now;
            for (i, b) in boards.iter_mut().enumerate() {
                let regs = &mut b.matrix.0.regs;
                regs.us.set(ORIGIN.wrapping_add(tick));
                regs.service();
                if (45_000..80_000).contains(&tick) && tick % 5000 == phase {
                    assert!(regs.radio.is_empty());
                    regs.expect_read(&burst);
                    b.radio.link.data_ready();
                }
                if tick % 1000 == 0 {
                    regs.held = i == 1 && (50..70).contains(&now);
                    b.scan(now).unwrap();
                } else {
                    b.poll().unwrap();
                }
                assert!(
                    b.matrix
                        .0
                        .regs
                        .us
                        .get()
                        .wrapping_sub(ORIGIN.wrapping_add(tick))
                        < 50
                );
            }
        }
        let peer = peer.borrow();
        let [(press, 1), (release, 0)] = peer.layer_edges[..] else {
            panic!("{:?}", peer.layer_edges)
        };
        maximum = maximum.max((press - 54000).max(release - 74000));
        assert_eq!(peer.controller.matrix().rows(), [0; 5]);
        let telemetry = peer.controller.telemetry();
        assert_eq!(telemetry.left.status, Some(1));
        assert_eq!(telemetry.right.status, Some(1));
        for b in &boards {
            assert!(b.half.online());
            assert_eq!(b.matrix.0.regs.misses, 0);
            assert!(b.matrix.0.regs.radio.is_empty());
            assert_eq!(b.half.monitor.status(), Some(1));
            assert_eq!(b.half.lights().layer(), Some(0));
            let frames = &b.matrix.0.regs.frames;
            assert_eq!(frames[frames.len() - 2][2..6], [0, 204, 0, 0]);
            assert_eq!(frames.last().unwrap()[2..6], [204, 0, 0, 0]);
        }
    }
    std::println!("Maximum simulated layer delay after debounce: {maximum} us");
    assert!(maximum <= 900);
}

#[test]
fn arming_ready_catches_early_levels_and_short_pulses_without_spinning() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    assert!(driver.radio.link.prepare_wait(|| (false, false)));
    driver.matrix.0.regs.expect_radio(&[255; 2], &[2, 0x84]);
    assert!(!driver.radio.link.prepare_wait(|| (true, false)));
    assert!(!driver.radio.link.prepare_wait(|| panic!()));
    drain(&mut driver).unwrap();
    assert_eq!(driver.radio.link.transfer(), Transfer::Blocked);
    assert!(driver.radio.link.prepare_wait(|| (true, false)));
    driver.matrix.0.regs.expect_read(&wire(0x4022, &[1]));
    assert!(!driver.radio.link.prepare_wait(|| (true, true)));
    drain(&mut driver).unwrap();
    assert_eq!(driver.half.monitor.status(), Some(1));
    assert!(driver.radio.link.prepare_wait(|| (true, false)));
    driver.matrix.0.regs.expect_read(&wire(0x4022, &[2]));
    assert!(!driver.radio.link.prepare_wait(|| (false, true)));
    drain(&mut driver).unwrap();
    assert_eq!(driver.half.monitor.status(), Some(2));
    assert!(driver.radio.link.prepare_wait(|| (false, false)));
}

#[test]
fn stale_idle_status_retries_once_even_without_another_edge() {
    for stuck in [false, true] {
        let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
        driver.matrix.0.regs.expect_radio(&[255; 2], &[2, 0x82]);
        if stuck {
            driver.matrix.0.regs.expect_radio(&[255; 2], &[2, 0x82]);
        } else {
            driver.matrix.0.regs.expect_read(&wire(0x4022, &[1]));
        }
        assert!(!driver.radio.link.prepare_wait(|| (true, true)));
        drain(&mut driver).unwrap();
        assert_eq!(driver.half.monitor.status(), (!stuck).then_some(1));
        assert_eq!(driver.radio.link.transfer(), Transfer::Idle);
        for _ in 0..8 {
            assert!(driver.radio.link.prepare_wait(|| (true, false)));
        }
        driver.matrix.0.regs.expect_read(&wire(0x4022, &[2]));
        assert!(!driver.radio.link.prepare_wait(|| (true, true)));
        drain(&mut driver).unwrap();
        assert_eq!(driver.half.monitor.status(), Some(2));
    }
}

const IDENTITY: &[u8; 6] = b"ABCDEF";

fn open_pipe<'a>(
    driver: &mut Driver<Model>,
    half: &'a mut Half,
    pipe: u8,
    split: usize,
) -> Radio<'a> {
    let port = &mut driver.matrix.0;
    let bus = &mut driver.radio;
    let address = [0x78, 0x56, 0x34, 0x12];

    half.keys.scan(0, [1; 5]);
    half.keys.scan(5, [1; 5]);
    half.handover_held = half.keys.stable;
    let mut setup = half.start_radio(6, 0, 200).unwrap();
    assert!(setup.track_held(6, || [0; 5]));
    assert!(setup.track_held(8, || [0; 5]));
    assert!(!setup.track_held(9, || [0; 5]));
    assert!(!setup.track_held(12, || panic!()));
    let up = wire(0x4012, &[pipe]);
    let events = [up.clone(), wire(0x4011, &[pipe])].concat();
    for (command, payload, reply, data) in [
        (1, &[][..], 0x8001, &[1][..]),
        (4, &[], 0x8004, IDENTITY),
        (5, &[], 0x8005, &[0; 8]),
        (0x13, &[2], 0x8002, &[0; 2]),
        (0x217, &[8], 0x8002, &[0; 2]),
        (0x219, &address, 0x8002, &[0; 2]),
        (0x11, &[], 0x8002, &[0; 2]),
        (0x15, &[pipe], 0x8002, &[0; 2]),
    ] {
        assert!(bus.link.prepare_wait(|| (false, false)));
        port.regs.expect_write(&wire(command, payload));
        let mut burst = wire(reply, data);
        if command == 0x15 {
            burst.extend_from_slice(&events[..split]);
        }
        port.regs.expect_read(&burst);
        assert_eq!(
            bus.link.advance_startup(13, &mut setup).unwrap(),
            StartupState::WaitMs(200)
        );
        while bus.ready() {
            bus.service(port, |frame| setup.accept(13, frame)).unwrap();
        }
        assert!(port.regs.selected.is_none());
        assert!(port.regs.radio.is_empty());
    }
    let mut radio = setup.finish().unwrap();
    assert_eq!(
        radio.pipe(),
        if split < up.len() {
            Pipe::Down
        } else {
            Pipe::Up
        }
    );
    if split < events.len() {
        assert!(!radio.transmit(|_| panic!()).unwrap());
        port.regs.expect_read(&events[split..]);
        assert!(!bus.link.prepare_wait(|| (true, true)));
        while bus.ready() {
            bus.service(port, |frame| radio.receive(frame)).unwrap();
        }
    }
    assert_eq!(radio.pipe(), Pipe::Up);
    radio
}

fn exchange(driver: &mut Driver<Model>, radio: &mut Radio<'_>, request: &[u8], reply: &[u8]) {
    let port = &mut driver.matrix.0;
    let bus = &mut driver.radio;
    port.regs.expect_write(request);
    if reply.is_empty() {
        port.regs.expect_radio(&[255; 2], &[2, 0x82]);
    } else {
        port.regs.expect_read(reply);
    }
    assert!(
        radio
            .transmit(|frame| bus.link.send(&frame).unwrap())
            .unwrap()
    );
    while bus.ready() {
        bus.service(port, |frame| radio.receive(frame)).unwrap();
    }
    assert!(bus.link.prepare_wait(|| (false, false)));
    assert!(port.regs.selected.is_none());
    assert!(port.regs.radio.is_empty());
}

#[test]
fn each_pipe_opens_through_the_same_fifo_and_waits_for_its_link_event() {
    for (right, pipe) in [(false, 1), (true, 2)] {
        for split in 0..=18 {
            let mut driver = Driver::new(Model::new(Default::default(), right), 37).unwrap();
            let mut half = Half::with_stored_address(driver.half.side, [0x78, 0x56, 0x34, 0x12]);
            let mut radio = open_pipe(&mut driver, &mut half, pipe, split);
            let read = Frame::read_pipe(driver.half.side).command;
            exchange(
                &mut driver,
                &mut radio,
                &wire(read, &[]),
                &wire(read | 0x8000, &[]),
            );
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

fn packet(device: u8, command: u8, payload: &[u8]) -> Vec<u8> {
    use dygma_protocol::{MAX_RF_SIZE, Packet};
    Packet {
        device,
        command,
        more: false,
        payload,
    }
    .write_rf(&mut [0; MAX_RF_SIZE])
    .unwrap()
    .to_vec()
}

#[test]
fn a_cable_switch_at_any_spi_byte_requires_a_fresh_probe() {
    use dygma_protocol::{Side, rf};
    for (right, pipe, write) in [(false, 1, 0x17), (true, 2, 0x18)] {
        let side = if right { Side::Right } else { Side::Left };
        let read = Frame::read_pipe(side).command;
        let query = wire(read, &[]);
        let probe = wire(read | 0x8000, &packet(rf::NEURON, 1, &[]));
        let stream = [
            probe.clone(),
            wire(0x4013, &[pipe]),
            wire(0x4022, &[1]),
            wire(0x4012, &[pipe]),
            wire(0x4011, &[pipe]),
        ]
        .concat();
        for split in 0..=stream.len() {
            let mut driver = Driver::new(Model::new(Default::default(), right), 37).unwrap();
            let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
            let mut radio = open_pipe(&mut driver, &mut half, pipe, 18);
            exchange(&mut driver, &mut radio, &query, &stream[..split]);
            radio.cable();
            if split < stream.len() {
                let port = &mut driver.matrix.0;
                let bus = &mut driver.radio;
                port.regs.expect_read(&stream[split..]);
                bus.link.data_ready();
                while bus.ready() {
                    bus.service(port, |frame| radio.receive(frame)).unwrap();
                }
            }
            radio.advance(250, true, || panic!("duplicate matrix scan"));
            assert!(!radio.transmit(|_| panic!()).unwrap());
            assert_eq!(radio.wake(250, true).in_ms, None);
            assert_eq!(radio.cable().monitor.status(), Some(1));
            radio.resume(251).unwrap();
            assert_eq!(radio.pipe(), Pipe::Up);
            if split < probe.len() {
                exchange(&mut driver, &mut radio, &wire(1, &[]), &wire(0x8001, &[1]));
            }
            exchange(&mut driver, &mut radio, &query, &probe);
            let connected = wire(
                write,
                &packet(rf::side_device(side), 2, rf::Handover::OFFER),
            );
            exchange(&mut driver, &mut radio, &connected, &wire(0x8002, &[0, 0]));
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

#[test]
fn lost_status_recovers_on_the_shared_bus_without_reopening_the_radio() {
    use dygma_protocol::{HAS_KEYS, rf};
    for (right, pipe, write) in [(false, 1, 0x17), (true, 2, 0x18)] {
        let mut driver = Driver::new(Model::new(Default::default(), right), 37).unwrap();
        let side = driver.half.side;
        let device = rf::side_device(side);
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        let mut radio = open_pipe(&mut driver, &mut half, pipe, 18);
        let read = Frame::read_pipe(side).command;
        let query = wire(read, &[]);
        let reconnect = [wire(0x4013, &[pipe]), wire(0x4012, &[pipe])].concat();
        radio.advance(14, false, || [0; 5]);
        exchange(&mut driver, &mut radio, &query, &reconnect);
        exchange(&mut driver, &mut radio, &wire(1, &[]), &[]);
        radio.advance(213, false, || panic!());
        assert_eq!(radio.wake(213, true).in_ms, Some(1));
        assert!(!radio.transmit(|_| panic!()).unwrap());
        radio.advance(214, false, || panic!());
        let recovery = [wire(0x8001, &[1]), wire(0x8004, IDENTITY)].concat();
        exchange(&mut driver, &mut radio, &wire(4, &[]), &recovery);
        let incoming = |cmd| wire(read | 0x8000, &packet(rf::NEURON, cmd, &[]));
        let outgoing = |cmd, payload: &[u8]| wire(write, &packet(device, cmd, payload));
        exchange(&mut driver, &mut radio, &query, &incoming(1));
        let ack = wire(0x8002, &[0, 0]);
        let ready = [ack.clone(), wire(0x4011, &[pipe])].concat();
        exchange(
            &mut driver,
            &mut radio,
            &outgoing(2, rf::Handover::OFFER),
            &ready,
        );
        exchange(&mut driver, &mut radio, &query, &incoming(2));
        exchange(&mut driver, &mut radio, &outgoing(HAS_KEYS, &[0; 5]), &ack);
        for (t, rows) in [(215, [1; 5]), (221, [0; 5])] {
            for now in t..=t + 5 {
                radio.advance(now, now == t, || rows);
            }
            exchange(&mut driver, &mut radio, &outgoing(HAS_KEYS, &rows), &ack);
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

#[cfg(feature = "dock-budget")]
#[test]
fn dock_board_waits_for_probe_and_keeps_local_keys_live() {
    for right in [false, true] {
        let mut regs = Model::new(Default::default(), right);
        regs.dock = Some(Default::default());
        let mut board = Driver::new(regs, 37).unwrap();
        board.half.address = dygma_protocol::rf::Address::new(0x12345678);
        let mut storage = None;
        let mut state = dock::Session::new(&mut storage, 8, 200);
        let mut clock = boot::Schedule::new(ORIGIN);
        let mut down = false;
        for tick in (0..80000u32).step_by(50) {
            let regs = &mut board.matrix.0.regs;
            regs.us.set(ORIGIN.wrapping_add(tick));
            regs.peer.borrow_mut().now = tick / 1000;
            if matches!(tick, 40000 | 46000 | 52000 | 58000) {
                regs.expect_read(&wire(0x4022, &[1]));
                regs.irq.pulse = Some(regs.us.get());
            }
            if tick == 8000 {
                let pipe = if right { 1 } else { 2 };
                for (request, data, command, reply) in [
                    (1, &[][..], 0x8001, &[1][..]),
                    (4, &[], 0x8004, &[0; 6]),
                    (5, &[], 0x8005, &[0; 8]),
                    (0x13, &[1], 0x8002, &[0; 2]),
                    (0x217, &[8], 0x8002, &[0; 2]),
                    (0x219, &[0x78, 0x56, 0x34, 0x12], 0x8002, &[0; 2]),
                    (0x11, &[], 0x8002, &[0; 2]),
                    (0x15, &[pipe], 0x8002, &[0; 2]),
                    (0x25, &[], 0x8025, &[2]),
                    (0x22, &[], 0x8022, &[1]),
                    (0x21, &[], 0x8021, &[0xd8, 0x0e]),
                ] {
                    regs.expect_write(&wire(request, data));
                    regs.expect_read(&wire(command, reply));
                }
            }
            regs.held = (40000..60000).contains(&tick);
            board.dock_cycle(&mut clock, &mut state).unwrap();
            let dock = board.matrix.0.regs.dock.as_ref().unwrap();
            if tick > 30000 {
                let t = dock.telemetry();
                assert_eq!((t.left.connected, t.right.connected), (!right, right));
            }
            let pressed = dock.matrix().rows().iter().any(|&row| row != 0);
            if tick > 70000 {
                let t = dock.telemetry();
                let info = if right { t.right } else { t.left };
                assert_eq!((info.level, info.status), (Some(40), Some(1)));
                assert!(!pressed)
            }
            down |= pressed;
        }
        assert!(down);
    }
}

#[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
#[test]
fn only_valid_dock_probes_switch_a_paired_offline_scanner() {
    for (device, command, more, body, corrupt, online, paired, expected) in [
        (8, 1, false, &[][..], false, false, true, true),
        (8, 1, false, &[], true, false, true, false),
        (8, 1, false, &[], false, true, true, false),
        (8, 1, false, &[], false, false, false, false),
        (5, 1, false, &[], false, false, true, false),
        (8, 2, false, &[], false, false, true, false),
        (8, 1, true, &[], false, false, true, false),
        (8, 1, false, &[0], false, false, true, false),
    ] {
        let mut half = Half::new(dygma_protocol::Side::Left);
        if paired {
            half.address = dygma_protocol::rf::Address::new(0x12345678);
        }
        if online {
            half.phase = crate::Phase::Online;
        }
        half.step = Step::Reply;
        let slot = dygma_protocol::Packet {
            device,
            command,
            more,
            payload: body,
        }
        .to_spi_slot()
        .unwrap();
        half.frame[..2].copy_from_slice(&[34, 3]);
        half.frame[2..].copy_from_slice(&slot);
        if corrupt {
            half.frame[5] ^= 1;
        }
        let result = half.complete();
        assert_eq!(result.is_ok(), expected || device == 5);
        assert_eq!(half.dock_probe, expected);
        half.restart_link();
        assert!(!half.dock_probe);
    }
}
