use super::*;
use dygma_protocol::HAS_KEYS;

fn finish_startup<'a>(
    mut board: Driver<Model, RadioStartup<'a>>,
    scheduler: &mut idle::Scheduler,
) -> Driver<Model, Radio<'a>> {
    for _ in 0..5000 {
        board.cycle(scheduler).unwrap();
        if board.half.outcome().is_some() {
            break;
        }
    }
    assert_eq!(board.half.outcome(), Some(Ready));
    assert!(board.matrix.0.regs.radio.is_empty());
    board.switch(|setup| setup.finish().unwrap())
}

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
    let mut board = finish_startup(board, &mut scheduler);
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
        (0x22, &[2], Some((41, 2))),
        (0x21, &[0x3b, 0x10], Some((40, 100))),
    ] {
        regs.expect_write(&wire(query, &[]));
        regs.expect_read(&wire(query | 0x8000, value));
        if let Some((command, byte)) = report {
            expect_output(regs, side, command, &[byte], false);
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
        let board = finish_startup(board, &mut scheduler);
        assert_eq!(board.half.pipe(), Pipe::Up);
        assert!(!board.half.parked);
        assert_eq!(board.matrix.0.regs.last, Some(last));
    }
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
