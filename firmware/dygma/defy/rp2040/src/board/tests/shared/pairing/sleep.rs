use super::*;

mod wireless;

const ZERO: u32 = u32::MAX - 14_400;

fn start(board: &mut Driver<Model, impl Cable>) -> idle::Scheduler {
    board.matrix.0.regs.us.set(ZERO - 1);
    let scheduler = board.scheduler();
    board.matrix.0.regs.us.set(ZERO.wrapping_add(14_000));
    scheduler
}

fn return_cable(board: &mut Driver<Model, RadioStartup<'_>>) -> idle::Scheduler {
    board.half.cable();
    start(board)
}

fn run_until(board: &mut Driver<Model, impl Cable>, scheduler: &mut idle::Scheduler, end: u32) {
    for _ in 0..100_000 {
        let regs = &mut board.matrix.0.regs;
        let elapsed = regs.us.get().wrapping_sub(ZERO);
        if elapsed >= end {
            return;
        }
        regs.peer.borrow_mut().now = elapsed / 1000;
        regs.service();
        board.cycle(scheduler).unwrap();
        assert!(board.matrix.0.regs.irq.alarm.is_none());
    }
    panic!("scheduler did not settle");
}

#[test]
fn a_ready_pulse_and_key_press_during_pwm_survive_the_timer_wrap() {
    for side in [Side::Left, Side::Right] {
        for offset in 0..=801 {
            let (peer, [left, right]) = pair();
            let (board, pipe) = if side == Side::Left {
                (left, 1)
            } else {
                (right, 2)
            };
            let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
            let mut board = disabling(board, &mut half, pipe, &[]);
            let mut scheduler = return_cable(&mut board);
            board.paint([7; 198]).unwrap();
            let regs = &mut board.matrix.0.regs;
            let pulse = regs.dma.unwrap().wrapping_add(offset);
            regs.irq.pulse = Some(pulse);
            regs.irq.press = Some(pulse);
            regs.expect_read(&wire(0x8002, &[0, 0]));
            for step in 0..6 {
                expect_step(regs, pipe, step, &ADDRESS);
            }
            run_until(&mut board, &mut scheduler, 75_000);
            let regs = &mut board.matrix.0.regs;
            assert!(regs.irq.pulse.is_none());
            assert!(regs.irq.ready_enabled);
            if (50..=800).contains(&offset) {
                assert!(regs.irq.wakes.contains(&pulse));
            }
            assert!(regs.radio.is_empty());
            assert_eq!(regs.frames[6][2..], [7; 198]);
            assert_eq!(regs.resets, 1);
            assert_eq!(board.half.cable().lights().layer(), Some(1));
            regs.held = false;
            run_until(&mut board, &mut scheduler, 100_000);
            assert_eq!(board.half.cable().lights().layer(), Some(0));
            assert!(matches!(peer.borrow().layer_edges[..], [(_, 1), (_, 0)]));
            assert_eq!(board.matrix.0.regs.misses, 0);
            assert_eq!(board.half.finish().unwrap().pipe(), Pipe::Up);
        }
    }
}

#[test]
fn a_missing_disable_status_and_busy_role_interrupt_the_long_sleep() {
    let (_, [_, board]) = pair();
    let mut half = Half::with_stored_address(Side::Right, [0x78, 0x56, 0x34, 0x12]);
    let mut board = disabling(board, &mut half, 2, &[]);
    let mut scheduler = return_cable(&mut board);
    run_until(&mut board, &mut scheduler, 99_000);
    board.half.cable().lights.asleep = true;
    let regs = &mut board.matrix.0.regs;
    regs.expect_write(&wire(4, &[]));
    regs.expect_read(&[wire(0x8002, &[0, 0]), wire(0x8004, IDENTITY)].concat());
    for step in 0..6 {
        expect_step(regs, 2, step, &ADDRESS);
    }
    let requests = regs.radio.len();
    run_until(&mut board, &mut scheduler, 214_000);
    assert_eq!(board.matrix.0.regs.radio.len(), requests);
    run_until(&mut board, &mut scheduler, 215_000);
    assert_eq!(board.matrix.0.regs.us.get(), ZERO.wrapping_add(215_000));
    assert_eq!(board.half.wake_in_ms(215), Some(0));
    run_until(&mut board, &mut scheduler, 225_000);
    assert!(board.matrix.0.regs.radio.is_empty());
    let mut board = board.switch(|setup| setup.finish().unwrap());
    assert_eq!(board.half.pipe(), Pipe::Up);
    let regs = &mut board.matrix.0.regs;
    regs.irq.pulse = Some(regs.us.get().wrapping_add(500));
    regs.expect_write(&wire(0x25, &[]));
    regs.expect_read(&wire(0x4022, &[2]));
    for _ in 0..1000 {
        board.cycle(&mut scheduler).unwrap();
        if board.half.cable().monitor.status() == Some(2) {
            break;
        }
    }
    assert_eq!(board.half.cable().monitor.status(), Some(2));
    assert!(board.matrix.0.regs.radio.is_empty());
}

#[test]
fn a_plain_wired_half_leaves_the_radio_interrupt_alone() {
    let (_, [mut board, _]) = pair();
    let mut scheduler = board.scheduler();
    board.matrix.0.regs.irq.pulse = Some(0);
    for _ in 0..1000 {
        board.cycle(&mut scheduler).unwrap();
    }
    let regs = &board.matrix.0.regs;
    assert!(!regs.irq.wakes.is_empty());
    assert!(!regs.irq.ready_enabled);
    assert_eq!(regs.irq.pulse, Some(0));
}

#[test]
fn a_blocked_link_still_wakes_at_both_pairing_deadlines() {
    let (_, [board, _]) = pair();
    let mut half = Half::with_stored_address(Side::Left, [0x78, 0x56, 0x34, 0x12]);
    let mut board = disabling(board, &mut half, 1, &[]);
    let mut scheduler = return_cable(&mut board);
    let regs = &mut board.matrix.0.regs;
    regs.irq.high = true;
    regs.expect_radio(&[255; 2], &[2, 0x84]);
    run_until(&mut board, &mut scheduler, 99_000);
    assert_eq!(board.radio.link.transfer(), Transfer::Blocked);
    board.half.cable().lights.asleep = true;
    let regs = &mut board.matrix.0.regs;
    let first = regs.irq.wakes.len();
    regs.irq.pulse = Some(ZERO.wrapping_add(412_000));
    regs.expect_radio(&[255; 2], &[2, 0x84]);
    for end in [214_000, 414_000] {
        run_until(&mut board, &mut scheduler, end);
        assert_eq!(board.matrix.0.regs.us.get(), ZERO.wrapping_add(end));
        assert_eq!(board.half.wake_in_ms(end / 1000), Some(0));
    }
    run_until(&mut board, &mut scheduler, 416_000);
    let regs = &board.matrix.0.regs;
    let wakes = &regs.irq.wakes[first..];
    assert!(wakes.contains(&ZERO.wrapping_add(412_000)));
    assert!(wakes.len() < 90);
    assert!(regs.radio.is_empty());
    assert_eq!(board.half.wake_in_ms(416), None);
    assert_eq!(board.half.advance(416, |_| panic!()), TimedOut);
}

#[test]
fn the_last_ready_edge_cannot_extend_a_role_deadline() {
    for pulse in [213_500, 213_999, 214_000, 214_001] {
        let (_, [board, _]) = pair();
        let mut half = Half::with_stored_address(Side::Left, [0x78, 0x56, 0x34, 0x12]);
        let mut board = disabling(board, &mut half, 1, &wire(0x8002, &[0, 0]));
        let mut scheduler = return_cable(&mut board);
        let regs = &mut board.matrix.0.regs;
        regs.expect_radio(&[255; 2], &[2, 0x84]);
        run_until(&mut board, &mut scheduler, 99_000);
        board.half.cable().lights.asleep = true;
        assert_eq!(board.radio.link.transfer(), Transfer::Blocked);
        let regs = &mut board.matrix.0.regs;
        regs.irq.pulse = Some(ZERO.wrapping_add(pulse));
        let early = pulse == 213_500;
        if early {
            for step in 1..6 {
                expect_step(regs, 1, step, &ADDRESS);
            }
        } else {
            regs.expect_read(&wire(0x4022, &[2]));
        }
        run_until(&mut board, &mut scheduler, 230_000);
        assert_eq!(board.radio.link.transfer(), Transfer::Idle);
        assert!(board.matrix.0.regs.radio.is_empty());
        if early {
            assert_eq!(board.half.finish().unwrap().pipe(), Pipe::Up);
        } else {
            assert_eq!(board.half.cable().monitor.status(), Some(2));
            assert_eq!(board.half.advance(230, |_| panic!()), TimedOut);
        }
    }
}

fn expect_monitor(regs: &mut Model) {
    for (cmd, reply) in [
        (1, &[1][..]),
        (4, &IDENTITY[..]),
        (5, &[0; 8][..]),
        (0x25, &[2]),
        (0x22, &[1]),
        (0x21, &[0xd8, 0x0e]),
    ] {
        regs.expect_write(&wire(cmd, &[]));
        regs.expect_read(&wire(cmd | 0x8000, reply));
    }
}

#[test]
fn cabled_startup_probes_before_reading_battery_and_keeps_typing_on_timeout() {
    for available in [true, false] {
        let (peer, boards) = pair();
        for (index, board) in boards.into_iter().enumerate() {
            let mut board = board.switch(|half| crate::board::shared::Monitored {
                half,
                retry: true,
                startup: crate::coprocessor::Startup::new(14, 8, 30),
            });
            let mut scheduler = start(&mut board);
            run_until(&mut board, &mut scheduler, 21_000);
            let regs = &mut board.matrix.0.regs;
            assert!(!regs.irq.ready_enabled);
            if available {
                expect_monitor(regs);
            } else {
                regs.expect_write(&wire(1, &[]));
                regs.expect_radio(&[255; 2], &[2, 0x82]);
            }
            regs.irq.press = Some(ZERO.wrapping_add(23_000));
            run_until(&mut board, &mut scheduler, 70_000);
            assert_eq!(board.half.half.lights().layer(), Some(1));
            board.matrix.0.regs.held = false;
            run_until(&mut board, &mut scheduler, 100_000);
            assert_eq!(board.half.half.lights().layer(), Some(0));
            assert!(board.matrix.0.regs.radio.is_empty());
            assert_eq!(board.matrix.0.regs.irq.ready_enabled, available);
            if !available {
                assert!(board.half.startup.quiet(100));
                let regs = &mut board.matrix.0.regs;
                regs.expect_write(&wire(1, &[]));
                regs.expect_radio(&[255; 2], &[2, 0x82]);
                run_until(&mut board, &mut scheduler, 900_000);
                assert!(board.matrix.0.regs.radio.is_empty());
                assert!(!board.matrix.0.regs.irq.ready_enabled);
            }
            assert_eq!(
                board.half.startup.outcome(),
                Some(if available { Ready } else { TimedOut })
            );
            if available {
                for n in 1..=4 {
                    let regs = &mut board.matrix.0.regs;
                    regs.irq.pulse = Some(regs.us.get().wrapping_add(500));
                    regs.expect_read(&wire(0x4022, &[1]));
                    run_until(&mut board, &mut scheduler, 100_000 + n * 20_000);
                }
            }
            let state = peer.borrow().controller.telemetry();
            let side = if index == 0 { state.left } else { state.right };
            assert_eq!(side.status, available.then_some(1));
            assert_eq!(side.level, board.half.half.monitor.level());
            assert_eq!(side.level.is_some(), available);
            if available {
                let regs = &mut board.matrix.0.regs;
                regs.irq.pulse = Some(regs.us.get().wrapping_add(500));
                regs.expect_read(&wire(0x4001, &[]));
                run_until(&mut board, &mut scheduler, 200_000);
                assert!(board.half.startup.quiet(200));
                assert_eq!(board.half.half.monitor.level(), None);
                assert!(!board.matrix.0.regs.irq.ready_enabled);
                expect_monitor(&mut board.matrix.0.regs);
                run_until(&mut board, &mut scheduler, 500_000);
                assert_eq!(board.half.startup.outcome(), Some(Ready));
                assert_eq!(board.half.half.monitor.level(), side.level);
                assert!(board.matrix.0.regs.radio.is_empty());
                assert!(board.half.half.online());
            }
        }
    }
}
