use super::*;
use dygma_protocol::HAS_KEYS;

fn expect_output(regs: &mut Model, side: Side, command: u8, payload: &[u8], ready: bool) {
    let write = if side == Side::Left { 0x17 } else { 0x18 };
    let pipe = if side == Side::Left { 1 } else { 2 };
    let frame = packet(rf::side_device(side), command, payload);
    regs.expect_write(&wire(write, &frame));
    let mut status = wire(0x8002, &[0, 0]);
    if ready {
        status.extend(wire(0x4011, &[pipe]));
    }
    regs.expect_read(&status);
}

fn connected<'a>(half: &'a mut Half) -> (Driver<Model, Radio<'a>>, idle::Scheduler) {
    let side = half.side;
    let right = side == Side::Right;
    let mut driver = Driver::new(Model::new(Default::default(), right), 37).unwrap();
    driver.matrix.0.enable_strip(64).unwrap();
    let mut board = driver.switch(|_| half.start_radio(14, 8, 200).unwrap());
    let mut scheduler = start(&mut board);
    let regs = &mut board.matrix.0.regs;
    regs.irq.pulse = Some(ZERO.wrapping_add(15_000));
    run_until(&mut board, &mut scheduler, 22_000);
    let regs = &mut board.matrix.0.regs;
    assert!(regs.irq.pulse.is_some());
    assert!(!regs.irq.ready_enabled);
    assert!(regs.last.is_none());
    regs.expect_radio(&[255; 2], &[2, 0x82]);
    for (command, reply) in [(1, &[1][..]), (4, IDENTITY), (5, &[0; 8])] {
        regs.expect_write(&wire(command, &[]));
        regs.expect_read(&wire(0x8000 | command, reply));
    }
    for step in 1..6 {
        expect_step(
            regs,
            if right { 2 } else { 1 },
            step,
            &[0x78, 0x56, 0x34, 0x12],
        );
    }
    let mut board = board.connect_rf(&mut scheduler).unwrap();
    let regs = &mut board.matrix.0.regs;
    let read = Frame::read_pipe(side).command;
    regs.expect_write(&wire(read, &[]));
    regs.expect_read(&wire(read | 0x8000, &packet(rf::NEURON, 1, &[])));
    expect_output(regs, side, 2, rf::Handover::OFFER, true);
    let display = [
        packet(rf::NEURON, 2, &[]),
        packet(rf::NEURON, 52, &[1, 0, 0, 0]),
        packet(rf::NEURON, 20, &[255, 255, 0, 0]),
        packet(
            rf::NEURON,
            21,
            &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 0, 22, 44, 66, 0],
        ),
    ]
    .concat();
    regs.expect_write(&wire(read, &[]));
    regs.expect_read(&wire(read | 0x8000, &display));
    expect_output(regs, side, HAS_KEYS, &[0; 5], false);
    for (query, value, report) in [
        (0x25, &[2][..], None),
        (0x22, &[2], Some((41, &[2][..]))),
        (0x21, &[0x3b, 0x10], Some((40, &[100, 0x3b, 0x10][..]))),
    ] {
        regs.expect_write(&wire(query, &[]));
        regs.expect_read(&wire(query | 0x8000, value));
        if let Some((command, payload)) = report {
            expect_output(regs, side, command, payload, false);
        }
    }
    regs.irq.press = Some(ZERO.wrapping_add(55_000));
    run_until(&mut board, &mut scheduler, 55_000);
    let regs = &board.matrix.0.regs;
    assert!(regs.radio.is_empty());
    assert!(regs.last.is_none());
    assert!(regs.irq.columns);
    assert_eq!(regs.us.get(), ZERO.wrapping_add(55_000));
    assert!(
        regs.irq
            .wakes
            .iter()
            .all(|at| !(30_000..55_000).contains(&at.wrapping_sub(ZERO)))
    );
    assert_eq!(board.half.lights().rgbw(0), [22, 44, 66, 0]);
    assert_eq!(
        regs.frames.last().unwrap()[2..],
        board.half.lights().key_buffer()
    );
    assert_eq!(
        regs.strips.last().unwrap().1,
        board.half.lights().strip_buffer(64)
    );
    (board, scheduler)
}

#[test]
fn unplugging_during_disable_keeps_the_decoder_and_stops_cable_checks() {
    for (i, board) in pair().1.into_iter().enumerate() {
        let pipe = i as u8 + 1;
        let mut half = Half::with_stored_address(board.half.side, [0x78, 0x56, 0x34, 0x12]);
        let ack = wire(0x8002, &[0, 0]);
        let mut board = disabling(board, &mut half, pipe, &ack[..5]);
        let mut scheduler = return_cable(&mut board);
        run_until(&mut board, &mut scheduler, 80_000);
        assert!(board.half.cable().online());
        unplug(board.half.cable(), 80);
        board.half.resume(80).unwrap();
        let regs = &mut board.matrix.0.regs;
        let last = regs.last.unwrap();
        regs.irq.pulse = Some(ZERO.wrapping_add(90_000));
        regs.expect_read(&ack[5..]);
        for step in 0..6 {
            expect_step(regs, pipe, step, &ADDRESS);
        }
        let board = board.connect_rf(&mut scheduler).unwrap();
        assert_eq!(board.half.pipe(), Pipe::Up);
        assert!(!board.half.parked);
        assert_eq!(board.matrix.0.regs.last, Some(last));
    }
}

#[test]
fn rf_startup_requires_the_cable_to_release_the_matrix() {
    let (_, [board, _]) = pair();
    let mut half = Half::with_stored_address(Side::Left, ADDRESS);
    let mut board = board.switch(|_| half.start_radio(14, 8, 200).unwrap());
    let mut scheduler = return_cable(&mut board);
    assert!(matches!(
        board.connect_rf(&mut scheduler),
        Err(Error::UnexpectedCommand)
    ));
}

#[test]
fn wireless_keys_and_lights_wake_without_a_wired_poll() {
    for side in [Side::Left, Side::Right] {
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        let (mut board, mut scheduler) = connected(&mut half);
        for (down, until) in [(true, 65_000), (false, 100_000)] {
            let regs = &mut board.matrix.0.regs;
            regs.held = down;
            expect_output(regs, side, HAS_KEYS, &[u8::from(down), 0, 0, 0, 0], false);
            if !down {
                expect_output(regs, side, HAS_KEYS, &[0; 5], false);
            }
            run_until(&mut board, &mut scheduler, until);
            assert!(board.matrix.0.regs.radio.is_empty());
        }
        let first = board.matrix.0.regs.irq.wakes.len();
        run_until(&mut board, &mut scheduler, 900_000);
        let regs = &board.matrix.0.regs;
        assert_eq!(regs.irq.wakes.len() - first, 8);
        assert!(regs.last.is_none());
        assert_eq!(board.half.pipe(), Pipe::Up);
        drop(board);
        assert_eq!(half.monitor.level(), Some(100));
    }
}

#[test]
fn a_key_waiting_for_capacity_cannot_escape_after_cable_return_or_timeout() {
    for side in [Side::Left, Side::Right] {
        for cable in [true, false] {
            let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
            let (mut board, mut scheduler) = connected(&mut half);
            let regs = &mut board.matrix.0.regs;
            regs.expect_radio(&[255; 2], &[2, 0x84]);
            run_until(&mut board, &mut scheduler, 65_000);
            assert_eq!(board.radio.link.transfer(), Transfer::Blocked);
            let regs = &mut board.matrix.0.regs;
            regs.held = false;
            regs.expect_read(&wire(0x4022, &[1]));
            if cable {
                board.half.cable();
                regs.irq.pulse = Some(ZERO.wrapping_add(66_500));
                run_until(&mut board, &mut scheduler, 105_000);
                assert!(board.half.cable().online());
                assert!(board.matrix.0.regs.last.is_some());
                unplug(board.half.cable(), 105);
                board.half.resume(105).unwrap();
                let regs = &mut board.matrix.0.regs;
                let last = regs.last;
                regs.expect_write(&wire(1, &[]));
                regs.expect_read(&wire(0x8001, &[1]));
                run_until(&mut board, &mut scheduler, 300_000);
                assert_eq!(board.matrix.0.regs.last, last);
                assert_eq!(board.half.pipe(), Pipe::Up);
            } else {
                regs.irq.pulse = Some(ZERO.wrapping_add(260_500));
                expect_output(regs, side, HAS_KEYS, &[0; 5], false);
                regs.expect_write(&wire(1, &[]));
                regs.expect_read(&wire(0x8001, &[1]));
                expect_output(regs, side, HAS_KEYS, &[0; 5], false);
                expect_output(regs, side, 41, &[1], false);
                run_until(&mut board, &mut scheduler, 300_000);
                assert!(board.matrix.0.regs.last.is_none());
                assert_eq!(board.half.pipe(), Pipe::Up);
            }
            assert!(board.matrix.0.regs.radio.is_empty());
            assert_eq!(board.radio.link.transfer(), Transfer::Idle);
            drop(board);
            assert_eq!(half.monitor.status(), Some(1));
        }
    }
}

#[test]
fn cabled_keys_keep_battery_reads_after_rf_handover() {
    for side in [Side::Left, Side::Right] {
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        let (mut board, mut scheduler) = connected(&mut half);
        board.half.cable();
        let regs = &mut board.matrix.0.regs;
        regs.held = false;
        for (command, value) in [(0x25, &[2][..]), (0x22, &[0]), (0x21, &[0xd8, 0x0e])] {
            regs.expect_write(&wire(command, &[]));
            regs.expect_read(&wire(command | 0x8000, value));
        }
        for n in 1..=11 {
            run_until(&mut board, &mut scheduler, n * 100_000);
        }
        assert!(board.half.cable().online());
        assert_eq!(board.half.cable().monitor.status(), Some(0));
        let level = board.half.cable().monitor.level().unwrap();
        assert!(level < 100);
        let state = board.matrix.0.regs.peer.borrow().controller.telemetry();
        let info = if side == Side::Left {
            state.left
        } else {
            state.right
        };
        assert_eq!(info.level, Some(level));
        unplug(board.half.cable(), 1100);
        board.half.resume(1100).unwrap();
        let regs = &mut board.matrix.0.regs;
        let last = regs.last;
        regs.irq.pulse = Some(regs.us.get().wrapping_add(500));
        regs.expect_read(&wire(0x4022, &[1]));
        run_until(&mut board, &mut scheduler, 1_150_000);
        assert_eq!(board.matrix.0.regs.last, last);
        assert_eq!(board.half.pipe(), Pipe::Up);
        assert_eq!(board.half.cable().monitor.status(), Some(1));
        assert!(board.matrix.0.regs.radio.is_empty());
    }
}

#[test]
fn blocked_battery_query_expires_without_retrying_or_stalling_wired_keys() {
    let mut half = Half::with_stored_address(Side::Right, [0x78, 0x56, 0x34, 0x12]);
    let (mut board, mut scheduler) = connected(&mut half);
    board.half.cable();
    let regs = &mut board.matrix.0.regs;
    regs.held = false;
    regs.expect_radio(&[255; 2], &[2, 0x84]);
    for n in 1..=31 {
        run_until(&mut board, &mut scheduler, n * 100_000);
    }
    assert_eq!(board.radio.link.transfer(), Transfer::Blocked);
    assert!(board.half.cable().online());
    assert_eq!(board.half.cable().monitor.level(), None);
    assert_eq!(board.half.cable().monitor.status(), None);
    let regs = &mut board.matrix.0.regs;
    regs.irq.pulse = Some(regs.us.get().wrapping_add(500));
    regs.expect_radio(&[255; 2], &[2, 0x82]);
    for (command, value) in [(0x25, &[2][..]), (0x22, &[0]), (0x21, &[0xd8, 0x0e])] {
        regs.expect_write(&wire(command, &[]));
        regs.expect_read(&wire(command | 0x8000, value));
    }
    run_until(&mut board, &mut scheduler, 3_150_000);
    assert_eq!(board.half.cable().monitor.status(), Some(0));
    assert!(board.half.cable().monitor.level().unwrap() < 100);
    assert!(board.matrix.0.regs.radio.is_empty());
}

#[test]
fn blocked_rf_expires_readings_without_spinning() {
    for side in [Side::Left, Side::Right] {
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        let (mut board, mut scheduler) = connected(&mut half);
        let regs = &mut board.matrix.0.regs;
        regs.expect_radio(&[255; 2], &[2, 0x84]);
        run_until(&mut board, &mut scheduler, 65_000);
        board.matrix.0.regs.held = false;
        run_until(&mut board, &mut scheduler, 100_000);
        let start = board.matrix.0.regs.irq.wakes.len();
        run_until(&mut board, &mut scheduler, 3_200_000);
        assert_eq!(board.radio.link.transfer(), Transfer::Blocked);
        assert!(board.matrix.0.regs.irq.wakes.len() - start <= 34);
        assert_eq!(board.half.cable().monitor.level(), None);
        assert_eq!(board.half.cable().monitor.status(), None);
    }
}

#[test]
fn cable_after_rf_probe_timeout_restores_keys_and_layer_lighting() {
    for board in pair().1 {
        let mut half = Half::with_stored_address(board.half.side, ADDRESS);
        let mut board = board.switch(|_| half.start_radio(14, 8, 30).unwrap());
        let mut scheduler = start(&mut board);
        let regs = &mut board.matrix.0.regs;
        regs.expect_write(&wire(1, &[]));
        regs.expect_radio(&[255; 2], &[2, 0x82]);
        for _ in 0..10_000 {
            board.cycle(&mut scheduler).unwrap();
            if board.half.outcome().is_some() {
                break;
            }
        }
        assert_eq!(board.half.outcome(), Some(TimedOut));
        assert!(board.matrix.0.regs.last.is_none());
        board.half.cable();
        run_until(&mut board, &mut scheduler, 80_000);
        assert!(board.half.cable().online());
        board.matrix.0.regs.irq.press = Some(ZERO.wrapping_add(85_000));
        run_until(&mut board, &mut scheduler, 110_000);
        assert_eq!(board.half.cable().lights().layer(), Some(1));
        board.matrix.0.regs.held = false;
        run_until(&mut board, &mut scheduler, 140_000);
        assert_eq!(board.half.cable().lights().layer(), Some(0));
        assert!(board.matrix.0.regs.radio.is_empty());
    }
}

#[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
#[test]
fn automatic_dock_and_return() {
    for press in 105..=115 {
        for release in [120, 560] {
            for side in [Side::Left, Side::Right] {
                let address = [0x78, 0x56, 0x34, 0x12];
                let mut half = Half::with_stored_address(side, address);
                let (mut board, mut scheduler) = connected(&mut half);
                let regs = &mut board.matrix.0.regs;
                regs.held = false;
                regs.irq.press = None;
                regs.dock = Some(Default::default());
                let mut detector = idle::Detector::default();
                let mut storage = None;
                let mut state = dock::Session::new(&mut storage, 8, 200);
                let mut finished = false;
                let mut removed = false;
                let mut down = false;
                let mut transient = false;
                let pipe = if side == Side::Left { 1 } else { 2 };
                for role in [1, 2] {
                    if role == 1 {
                        regs.expect_write(&wire(3, &[]));
                        regs.expect_read(&wire(0x4001, &[]));
                    }
                    for (command, reply) in [(1, &[1][..]), (4, IDENTITY), (5, &[0; 8])] {
                        regs.expect_write(&wire(command, &[]));
                        regs.expect_read(&wire(0x8000 | command, reply));
                    }
                    if role == 2 {
                        regs.expect_write(&wire(0x12, &[]));
                        regs.expect_read(&wire(0x8002, &[0, 0]));
                    }
                    if role == 1 {
                        for (command, data) in [
                            (0x13, &[1][..]),
                            (0x217, &[8]),
                            (0x219, &address),
                            (0x11, &[]),
                            (0x15, &[3 - pipe]),
                        ] {
                            regs.expect_write(&wire(command, data));
                            regs.expect_read(&wire(0x8002, &[0, 0]));
                        }
                        for (cmd, reply) in [(0x25, &[2][..]), (0x22, &[0]), (0x21, &[0x3b, 0x10])]
                        {
                            regs.expect_write(&wire(cmd, &[]));
                            regs.expect_read(&wire(0x8000 | cmd, reply));
                        }
                    } else {
                        for step in 1..6 {
                            expect_step(regs, pipe, step, &address);
                        }
                    }
                }
                let read = Frame::read_pipe(side).command;
                regs.expect_write(&wire(read, &[]));
                regs.expect_read(&wire(read | 0x8000, &packet(rf::NEURON, 1, &[])));
                let held = rf::Handover {
                    held: rf::KeyReport::new([1, 0, 0, 0, 0], [255; 5]),
                    queued: false,
                };
                let held = held.encode(&mut [0; 14]).to_vec();
                expect_output(
                    regs,
                    side,
                    2,
                    if release == 560 {
                        &held
                    } else {
                        rf::Handover::OFFER
                    },
                    true,
                );
                regs.expect_write(&wire(read, &[]));
                regs.expect_read(&wire(read | 0x8000, &packet(rf::NEURON, 2, &[])));
                if release == 560 {
                    expect_output(regs, side, HAS_KEYS, &[1, 0, 0, 0, 0], false);
                } else {
                    expect_output(regs, side, HAS_KEYS, &[0; 5], false);
                }
                for (cmd, reply) in [(0x25, &[2][..]), (0x22, &[0]), (0x21, &[0x3b, 0x10])] {
                    regs.expect_write(&wire(cmd, &[]));
                    regs.expect_read(&wire(0x8000 | cmd, reply));
                    if cmd == 0x22 {
                        expect_output(regs, side, 41, &[0], false);
                    }
                    if cmd == 0x21 {
                        expect_output(regs, side, 40, &[100, 0x3b, 0x10], false);
                    }
                }
                if release == 560 {
                    expect_output(regs, side, HAS_KEYS, &[0; 5], false);
                }
                for _ in 0..100_000 {
                    let regs = &mut board.matrix.0.regs;
                    let ms = regs.us.get().wrapping_sub(ZERO) / 1000;
                    regs.peer.borrow_mut().now = ms;
                    regs.service();
                    regs.held = (press..release).contains(&ms);
                    if let Some(d) = &regs.dock {
                        if regs.selected.is_none() {
                            regs.floating = (114..116).contains(&ms);
                        }
                        transient |= state.misses != 0;
                        down |= d.matrix().rows().iter().any(|&r| r != 0);
                        if ms >= 120 && regs.selected.is_none() {
                            assert!(down, "press={press}");
                            removed = true;
                            regs.dock = None;
                            regs.floating = true;
                        }
                    }
                    if removed && state.scanner.is_none() && regs.radio.is_empty() {
                        assert!(!board.half.parked);
                        assert_eq!(board.half.pipe(), Pipe::Up);
                        finished = true;
                        break;
                    }
                    board
                        .auto_cycle(&mut scheduler, &mut detector, &mut state)
                        .unwrap();
                }
                assert!(transient && finished && removed && board.matrix.0.regs.radio.is_empty());
            }
        }
    }
}

#[cfg(feature = "mixed-budget")]
#[test]
fn delayed_radio_boot_recovers_across_the_initial_status_timeout() {
    for delay in [114_000, 213_999, 214_000, 214_001, 314_000, 514_000] {
        for (index, board) in pair().1.into_iter().enumerate() {
            let mut half = Half::with_stored_address(board.half.side, ADDRESS);
            let mut board = board.switch(|_| half.start_radio(14, 8, 200).unwrap());
            let mut scheduler = start(&mut board);
            let regs = &mut board.matrix.0.regs;
            regs.floating = true;
            regs.expect_write(&wire(1, &[]));
            regs.expect_radio(&[255; 2], &[2, 0x82]);
            if delay > 464_000 {
                regs.expect_write(&wire(1, &[]));
                regs.expect_radio(&[255; 2], &[2, 0x82]);
            }
            regs.irq.pulse = Some(ZERO.wrapping_add(delay));
            regs.expect_read(&wire(0x4001, &[]));
            for (command, reply) in [(1, &[1][..]), (4, IDENTITY), (5, &[0; 8])] {
                regs.expect_write(&wire(command, &[]));
                regs.expect_read(&wire(0x8000 | command, reply));
            }
            for step in 1..6 {
                expect_step(regs, index as u8 + 1, step, &ADDRESS);
            }
            let mut board = board.connect_rf(&mut scheduler).unwrap();
            let mut detector = idle::Detector::default();
            for _ in 0..100_000 {
                board.mixed_cycle(&mut scheduler, &mut detector).unwrap();
                if board.half.pipe() == Pipe::Up
                    || board.matrix.0.regs.us.get().wrapping_sub(ZERO) > delay + 50_000
                {
                    break;
                }
            }
            assert_eq!(board.half.pipe(), Pipe::Up);
            assert!(board.matrix.0.regs.radio.is_empty());
        }
    }
}
