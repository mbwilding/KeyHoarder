use super::*;
use crate::radio::RadioStartup;
use StartupState::*;
use dygma_protocol::{Side, rf};

mod sleep;

const ADDRESS: [u8; 4] = 0xaabbccddu32.to_le_bytes();
const REPLACEMENT: [u8; 4] = 0x87654321u32.to_le_bytes();

fn disabling<'a>(
    mut board: Driver<Model>,
    half: &'a mut Half,
    pipe: u8,
    prefix: &[u8],
) -> Driver<Model, RadioStartup<'a>> {
    let mut radio = open_pipe(&mut board, half, pipe, 18);
    radio.cable().address = rf::Address::new(u32::from_le_bytes(ADDRESS));
    let mut setup = radio.reconfigure(14).unwrap();
    let bus = &mut board.radio;
    let port = &mut board.matrix.0;
    for (command, reply) in [
        (1, wire(0x8001, &[1])),
        (4, wire(0x8004, IDENTITY)),
        (5, wire(0x8005, &[0; 8])),
        (0x12, prefix.to_vec()),
    ] {
        port.regs.expect_write(&wire(command, &[]));
        if reply.is_empty() {
            port.regs.expect_radio(&[255; 2], &[2, 0x82]);
        } else {
            port.regs.expect_read(&reply);
        }
        assert_eq!(
            bus.link.advance_startup(14, &mut setup).unwrap(),
            WaitMs(200)
        );
        while bus.ready() {
            bus.service(port, |frame| setup.accept(14, frame)).unwrap();
        }
        assert!(port.regs.radio.is_empty());
        assert!(port.regs.selected.is_none());
    }
    board.switch(|_| setup)
}

fn response(
    board: &mut Driver<Model, RadioStartup<'_>>,
    now: u32,
    pipe: u8,
    next: &mut usize,
    expected: &[u8; 4],
) -> StartupState {
    let link = &mut board.radio.link;
    let idle = link.transfer() == Transfer::Idle;
    let state = link.advance_startup(now, &mut board.half).unwrap();
    if idle && link.transfer() != Transfer::Idle {
        expect_step(&mut board.matrix.0.regs, pipe, *next, expected);
        *next += 1;
    }
    state
}

fn expect_step(regs: &mut Model, pipe: u8, next: usize, expected: &[u8; 4]) {
    let (cmd, data, status): (_, &[u8], _) = match next {
        0 => (0x13, &[2], [4, 1]),
        1 => (0x13, &[2], [0, 0]),
        2 => (0x217, &[8], [0, 0]),
        3 => (0x219, expected, [0, 0]),
        4 => (0x11, &[], [0, 0]),
        5 => (0x15, &[pipe], [0, 0]),
        _ => panic!("setup continued after opening the pipe"),
    };
    regs.expect_write(&wire(cmd, data));
    let mut reply = wire(0x8002, &status);
    if cmd == 0x15 {
        reply.extend(wire(0x4012, &[pipe]));
        reply.extend(wire(0x4011, &[pipe]));
    }
    regs.expect_read(&reply);
}

fn unplug(half: &mut Half, now: u32) {
    half.begin(now).unwrap();
    assert_eq!(
        half.advance(|_| Err(Error::Truncated)),
        Err(Error::Truncated)
    );
    assert!(!half.online());
}

#[test]
fn cable_reconnect_during_disable_keeps_the_matrix_and_lighting_live() {
    for active in 0..2 {
        for split in 0..=10 {
            let (peer, boards) = pair();
            let [left, right] = &mut [Side::Left, Side::Right]
                .map(|side| Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]));
            let [a, b] = boards;
            let ack = wire(0x8002, &[0, 0]);
            let mut boards = [
                disabling(a, left, 1, &ack[..split]),
                disabling(b, right, 2, &ack[..split]),
            ];
            let mut next = [0; 2];
            let replacement = rf::Address::new(u32::from_le_bytes(REPLACEMENT)).unwrap();
            let early = split < ack.len();
            let expected = if early { &REPLACEMENT } else { &ADDRESS };
            for tick in (20_000u32..122_000).step_by(50) {
                let now = tick / 1000;
                peer.borrow_mut().now = now;
                if tick == 60_000 {
                    assert!(peer.borrow_mut().controller.request_rf_pairing(replacement));
                }
                for (i, board) in boards.iter_mut().enumerate() {
                    let regs = &mut board.matrix.0.regs;
                    regs.us.set(ORIGIN.wrapping_add(tick));
                    regs.service();
                    if tick == 20_000 {
                        regs.load = Load {
                            rearm_us: 120,
                            usb_us: 900,
                        };
                    }
                    let pipe = i as u8 + 1;
                    if tick == 75_000 {
                        let burst = [&ack[split..], &wire(0x4022, &[1])].concat();
                        regs.expect_read(&burst);
                        board.radio.link.data_ready();
                    }
                    if tick % 1000 == 0 {
                        regs.held = i == active && (70..94).contains(&now);
                        board.scan(now).unwrap();
                        assert!(
                            !board
                                .half
                                .track_held(now, || panic!("duplicate matrix scan"))
                        );
                        let state = response(board, now, pipe, &mut next[i], expected);
                        if now < 75 && split < 10 {
                            assert_eq!(state, WaitMs(214 - now));
                        } else if now >= 90 {
                            assert_eq!(state, Ready);
                        }
                    } else {
                        board.poll_at(now).unwrap();
                    }
                    assert!(
                        board
                            .matrix
                            .0
                            .regs
                            .us
                            .get()
                            .wrapping_sub(ORIGIN.wrapping_add(tick))
                            < 50
                    );
                    if tick == 90_000 || tick == 121_000 {
                        let half = board.half.cable();
                        assert!(half.online());
                        assert_eq!(half.lights().layer(), Some(u8::from(tick == 90_000)));
                        assert_eq!(
                            &board.matrix.0.regs.frames.last().unwrap()[2..],
                            half.lights().key_buffer()
                        );
                    }
                }
            }
            assert_eq!(next, [6; 2]);
            let peer = peer.borrow();
            assert!(
                matches!(peer.layer_edges[..], [(_, 1), (_, 0)]),
                "{:?}",
                peer.layer_edges
            );
            assert_eq!(peer.controller.matrix().rows(), [0; 5]);
            for board in boards {
                let mut board = board.switch(|setup| setup.finish().unwrap());
                assert_eq!(board.half.pipe(), Pipe::Up);
                assert!(!board.half.transmit(|_| panic!()).unwrap());
                assert_eq!(board.half.cable().rf_address(), Some(replacement));
                let expected = if early {
                    Error::UnexpectedCommand
                } else {
                    Error::UnexpectedDevice
                };
                assert_eq!(board.half.resume(122), Err(expected));
                assert!(board.half.cable().online());
                assert_eq!(board.half.cable().monitor.status(), Some(1));
                assert_eq!(board.matrix.0.regs.misses, 0);
                assert!(board.matrix.0.regs.radio.is_empty());
                assert!(board.matrix.0.regs.selected.is_none());
                let side = board.half.cable().side;
                unplug(board.half.cable(), 123);
                if early {
                    board.half.resume(123).unwrap();
                    assert!(
                        board
                            .half
                            .transmit(|frame| frame == Frame::read_pipe(side))
                            .unwrap()
                    );
                } else {
                    assert_eq!(board.half.resume(123), Err(Error::UnexpectedDevice));
                    assert!(!board.half.transmit(|_| panic!()).unwrap());
                    assert!(board.half.reconfigure(123).is_ok());
                }
            }
        }
    }
}

#[test]
fn late_ready_cannot_send_a_timed_out_role_selection() {
    for blocked_grant in [false, true] {
        let (peer, [board, _]) = pair();
        let mut half = Half::with_stored_address(Side::Left, [0x78, 0x56, 0x34, 0x12]);
        let mut board = disabling(board, &mut half, 1, &wire(0x8002, &[0, 0]));
        let regs = &mut board.matrix.0.regs;
        if blocked_grant {
            regs.expect_radio(&[255; 2], &[2, 0x82]);
            regs.expect_radio(&[2, 1], &[2, 0x82]);
        }
        regs.expect_radio(&[255; 2], &[2, 0x84]);
        assert_eq!(
            board
                .radio
                .link
                .advance_startup(15, &mut board.half)
                .unwrap(),
            WaitMs(199)
        );
        for tick in (15_000..236_000u32).step_by(50) {
            let now = tick / 1000;
            peer.borrow_mut().now = now;
            let regs = &mut board.matrix.0.regs;
            regs.us.set(ORIGIN.wrapping_add(tick));
            regs.service();
            if tick == 214_000 {
                assert_eq!(board.radio.link.transfer(), Transfer::Blocked);
                assert_eq!(board.half.advance(now, |_| panic!()), TimedOut);
                regs.expect_read(&wire(0x4022, &[2]));
                board.radio.link.data_ready();
            }
            if tick % 1000 == 0 {
                regs.held = (210..224).contains(&now);
                board.scan(now).unwrap();
            } else {
                board.poll_at(now).unwrap();
            }
        }
        assert_eq!(board.radio.link.transfer(), Transfer::Idle);
        assert!(board.matrix.0.regs.radio.is_empty());
        assert_eq!(board.half.cable().monitor.status(), Some(2));
        board.switch(|setup| assert!(setup.finish().is_none()));
        assert!(half.online());
        assert!(matches!(peer.borrow().layer_edges[..], [(_, 1), (_, 0)]));
    }
}

#[test]
fn unplug_during_disable_tracks_the_key_release_before_radio_returns() {
    let (peer, [board, _]) = pair();
    let mut half = Half::with_stored_address(Side::Left, [0x78, 0x56, 0x34, 0x12]);
    let mut board = disabling(board, &mut half, 1, &[]);
    for tick in (16_000..85_000u32).step_by(50) {
        let now = tick / 1000;
        peer.borrow_mut().now = now;
        let regs = &mut board.matrix.0.regs;
        regs.us.set(ORIGIN.wrapping_add(tick));
        regs.service();
        regs.held = now >= 65;
        if tick % 1000 == 0 {
            board.scan(now).unwrap();
        } else {
            board.poll_at(now).unwrap();
        }
    }
    let mut setup = board.half;
    assert_eq!(setup.resume(85), Err(Error::UnexpectedCommand));
    assert!(setup.cable().online());
    assert_ne!(setup.cable().handover_held, [0; 5]);
    unplug(setup.cable(), 85);
    setup.resume(85).unwrap();
    for t in 85..=90 {
        assert_eq!(setup.track_held(t, || [0; 5]), t < 88);
    }
    assert!(!setup.track_held(91, || panic!()));
    assert_eq!(setup.advance(91, |_| panic!()), WaitMs(123));
    board.matrix.0.regs.expect_read(&wire(0x8002, &[0, 0]));
    let bus = &mut board.radio;
    bus.link.data_ready();
    while bus.ready() {
        bus.service(&mut board.matrix.0, |frame| setup.accept(91, frame))
            .unwrap();
    }
    assert_eq!(
        setup.advance(91, |frame| frame.command == 0x13),
        WaitMs(200)
    );
    assert_eq!(setup.cable().keys.stable, [0; 5]);
}

#[test]
fn a_confirmed_restart_after_a_disable_timeout_clears_stale_battery_data() {
    let (_, [board, _]) = pair();
    let mut half = Half::with_stored_address(Side::Left, [0x78, 0x56, 0x34, 0x12]);
    let mut board = disabling(board, &mut half, 1, &[]);
    let setup = &mut board.half;
    setup
        .cable()
        .battery_event(Frame {
            command: 0x4022,
            payload: &[1],
        })
        .unwrap();
    assert_eq!(setup.cable().monitor.status(), Some(1));
    assert_eq!(setup.advance(414, |_| panic!()), TimedOut);
    let regs = &mut board.matrix.0.regs;
    regs.expect_read(&wire(0x4001, &[]));
    board.radio.link.data_ready();
    while !board.poll_at(415).unwrap() {}
    assert_eq!(board.half.advance(415, |_| panic!()), Restarted);
    assert_eq!(board.half.cable().monitor.status(), None);
}

#[test]
fn a_lost_disable_reply_needs_one_identity_before_the_role_can_open() {
    for right in [false, true] {
        let pipe = if right { 2 } else { 1 };
        for status in [None, Some([0, 0]), Some([1, 0])] {
            let board = Driver::new(Model::new(Default::default(), right), 37).unwrap();
            let mut half = Half::with_stored_address(board.half.side, [0x78, 0x56, 0x34, 0x12]);
            let mut board = disabling(board, &mut half, pipe, &[]);
            let port = &mut board.matrix.0;
            let bus = &mut board.radio;
            let setup = &mut board.half;
            assert_eq!(bus.link.advance_startup(213, setup).unwrap(), WaitMs(1));
            assert_eq!(bus.link.advance_startup(214, setup).unwrap(), WaitMs(200));
            port.regs.expect_write(&wire(4, &[]));
            let mut burst = status.map_or_else(Vec::new, |bytes| wire(0x8002, &bytes));
            burst.extend(wire(0x8004, IDENTITY));
            port.regs.expect_read(&burst);
            while bus.ready() {
                bus.service(port, |f| setup.accept(227, f)).unwrap();
            }
            assert!(port.regs.radio.is_empty());
            let mut next = 0;
            for now in 228..234 {
                let state = response(&mut board, now, pipe, &mut next, &ADDRESS);
                assert_eq!(state, WaitMs(if now < 230 { 414 - now } else { 200 }));
                let bus = &mut board.radio;
                while bus.ready() {
                    bus.service(&mut board.matrix.0, |frame| board.half.accept(now, frame))
                        .unwrap();
                }
            }
            assert_eq!(next, 6);
            assert_eq!(board.half.finish().unwrap().pipe(), Pipe::Up);
        }
    }
}

#[test]
fn a_missing_or_mismatched_identity_cannot_reopen_the_old_radio() {
    let (_, [board, _]) = pair();
    let mut half = Half::with_stored_address(Side::Left, [0x78, 0x56, 0x34, 0x12]);
    let mut board = disabling(board, &mut half, 1, &[]);
    let setup = &mut board.half;
    assert_eq!(setup.advance(250, |f| f.command == 4), WaitMs(164));
    for payload in [&[0, 0][..], &[1, 0], &[2, 0]] {
        setup
            .accept(
                251,
                Frame {
                    command: 0x8002,
                    payload,
                },
            )
            .unwrap();
    }
    assert_eq!(
        setup.accept(
            412,
            Frame {
                command: 0x8004,
                payload: b"ABCDEX"
            }
        ),
        Err(Error::UnexpectedDevice)
    );
    assert_eq!(setup.advance(413, |_| panic!()), WaitMs(1));
    assert_eq!(setup.advance(414, |_| panic!()), TimedOut);
    assert_eq!(
        setup.accept(
            415,
            Frame {
                command: 0x8004,
                payload: IDENTITY
            }
        ),
        Err(Error::UnexpectedCommand)
    );
    assert!(board.half.finish().is_none());
}
