#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod guest {
    use defy_half::{
        coprocessor::{Frame, StartupState},
        dock::{Cable, Peer, Scanner},
    };
    use dygma_protocol::{
        HAS_KEYS, MAX_RF_SIZE, Packet, SLOT_SIZE, Side,
        rf::{Address, Receive},
    };

    use defy_half::coprocessor::{
        MAX_FRAME,
        spi::{Link, Transfer},
    };

    type Slot = [u8; SLOT_SIZE];

    fn slot(device: u8, command: u8, payload: &[u8]) -> Slot {
        Packet {
            device,
            command,
            payload,
            more: false,
        }
        .to_spi_slot()
        .unwrap()
    }

    fn reply(scanner: &mut Scanner, now: u32, command: u16, payload: &[u8]) {
        scanner
            .accept_radio(now, Frame { command, payload })
            .unwrap();
    }

    fn transaction(
        link: &mut Link,
        scanner: &mut Scanner,
        now: u32,
        request: u16,
        command: u16,
        payload: &[u8],
        inspect: impl FnOnce(Frame),
    ) {
        assert!(matches!(link.transfer(), Transfer::Header([255, 255])));
        link.complete(&[2, 0x84], |_| panic!()).unwrap();
        assert_eq!(link.transfer(), Transfer::Blocked);
        assert!(link.prepare_wait(|| (false, false)));
        assert!(!link.prepare_wait(|| (true, true)));
        for status in [0x82, 0x82, 0x80, 0x80] {
            link.complete(&[2, status], |_| panic!()).unwrap();
        }
        let Transfer::WriteBody(data) = link.transfer() else {
            panic!()
        };
        let (frame, tail) = Frame::parse(data).unwrap();
        assert!(tail.is_empty());
        assert_eq!(frame.command, request);
        inspect(frame);
        let len = data.len();
        link.complete(&[0; MAX_FRAME][..len], |_| panic!()).unwrap();
        let mut bytes = [0; MAX_FRAME];
        let response = Frame { command, payload }.encode(&mut bytes).unwrap();
        for header in [[2, 0x85], [2, 0x85], [response.len() as u8 + 2, 3]] {
            link.complete(&header, |_| panic!()).unwrap();
        }
        assert_eq!(link.transfer(), Transfer::ReadBody(response.len()));
        let mut received = false;
        link.complete(response, |frame| {
            scanner.accept_radio(now, frame).unwrap();
            received = true;
        })
        .unwrap();
        assert!(received);
        assert_eq!(link.transfer(), Transfer::Idle);
    }

    fn setup(link: &mut Link, scanner: &mut Scanner, now: u32, pipe: u8) {
        for (request, command, payload) in [
            (1, 0x8001, &[1][..]),
            (4, 0x8004, &[0; 6]),
            (5, 0x8005, &[0; 8]),
            (0x13, 0x8002, &[0; 2]),
            (0x217, 0x8002, &[0; 2]),
            (0x219, 0x8002, &[0; 2]),
            (0x11, 0x8002, &[0; 2]),
            (0x15, 0x8002, &[0; 2]),
        ] {
            assert_eq!(scanner.service_radio(now, |_| false), StartupState::Blocked);
            assert_eq!(
                link.offer_dock(now, scanner).unwrap(),
                StartupState::WaitMs(200)
            );
            transaction(
                link,
                scanner,
                now,
                request,
                command,
                payload,
                |frame| match request {
                    0x13 => assert_eq!(frame.payload, &[1]),
                    0x15 => assert_eq!(frame.payload, &[pipe]),
                    _ => (),
                },
            );
        }
        assert_eq!(
            scanner.service_radio(now, |_| panic!()),
            StartupState::Ready
        );
    }

    fn remote_report(
        link: &mut Link,
        s: &mut Scanner,
        now: u32,
        pipe: u8,
        remote: &mut Peer,
        rows: [u8; 5],
    ) {
        let output = remote.scan(now, rows).unwrap();
        let mut packet = Packet::from_spi_slot(&output).unwrap();
        packet.device = pipe + 2;
        let mut bytes = [0; MAX_RF_SIZE];
        let data = packet.write_rf(&mut bytes).unwrap();
        reply(s, now, 0x4011, &[pipe]);
        let read = if pipe == 1 { 0x1f } else { 0x211 };
        link.offer_dock(now, s).unwrap();
        transaction(link, s, now, read, 0x8000 | read, data, |f| {
            assert!(f.payload.is_empty())
        });
        remote.accepted(now);
    }

    fn output(s: &mut Scanner, now: u32, rows: [u8; 5], expected: Slot) {
        let mut cable = Cable::default();
        let progress = s
            .service_cable(now, rows, |actual| cable.offer(actual))
            .unwrap();
        assert!(matches!(progress, Receive::Accepted(_)));
        for (i, (request, status)) in [
            (1, 0x82),
            (255, 0x84),
            (1, 0x82),
            (255, 0x80),
            (3, 0x80),
            (255, 0x80),
            (255, 0x82),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(!cable.advance(|_| Ok(false)).unwrap());
            let done = cable
                .advance(|bytes| {
                    assert_eq!(bytes[1], request);
                    if request == 3 {
                        assert_eq!(&bytes[2..], expected);
                    }
                    bytes[..2].copy_from_slice(&[2, status]);
                    Ok(true)
                })
                .unwrap();
            assert_eq!(done, i == 1 || i == 6);
            if i < 5 {
                assert!(!cable.offer(expected));
            }
        }
        assert!(cable.offer(expected));
    }

    fn exercise(local: Side, base: u32) {
        let (local_id, pipe, other) = if local == Side::Left {
            (9, 2, Side::Right)
        } else {
            (10, 1, Side::Left)
        };
        let remote_id = pipe + 8;
        let t = |n| base.wrapping_add(n);
        let idle = [0; 5];
        let press = [0, 4, 0, 0, 0];
        let mut s = Scanner::from_probe(
            local,
            Address::new(0x12345678).unwrap(),
            &slot(8, 1, &[]),
            base,
            1,
            200,
        )
        .unwrap();
        assert_eq!(s.service_radio(base, |_| panic!()), StartupState::WaitMs(1));
        output(&mut s, base, idle, slot(local_id, 2, &[]));
        assert!(
            s.receive_cable(base, &slot(local_id, 2, &[]), |_| panic!())
                .unwrap()
        );
        assert!(s.battery_request(base).is_none());
        let mut link = Link::default();
        let write = if pipe == 1 { 0x17 } else { 0x18 };
        setup(&mut link, &mut s, t(1), pipe);
        for (command, payload) in [
            (0x25, &[2][..]),
            (0x22, &[0][..]),
            (0x21, &4155u16.to_le_bytes()[..]),
        ] {
            assert_eq!(s.wake_in_ms(t(1), true), Some(0));
            assert_eq!(link.offer_dock(t(1), &mut s).unwrap(), StartupState::Ready);
            assert!(s.battery_request(t(1)).is_none());
            transaction(
                &mut link,
                &mut s,
                t(1),
                command,
                0x8000 | command,
                payload,
                |f| assert!(f.payload.is_empty()),
            );
        }
        output(&mut s, t(2), idle, slot(local_id, HAS_KEYS, &idle));
        output(&mut s, t(3), idle, slot(local_id, 40, &[100]));
        output(&mut s, t(4), idle, slot(local_id, 41, &[0]));
        for round in [10u32, 80] {
            let n = |offset: u32| t(round + offset);
            let mut remote = Peer::new(other);
            reply(&mut s, n(0), 0x4012, &[pipe]);
            assert_eq!(s.service_radio(n(0), |_| false), StartupState::Blocked);
            assert_ne!(s.wake_in_ms(n(0), false), Some(0));
            assert_eq!(s.wake_in_ms(n(0), true), Some(0));
            link.offer_dock(n(0), &mut s).unwrap();
            assert!(s.battery_request(n(0)).is_none());
            transaction(&mut link, &mut s, n(1), write, 0x8002, &[0, 0], |f| {
                remote.receive_rf(f.payload).unwrap()
            });
            remote_report(&mut link, &mut s, n(2), pipe, &mut remote, idle);
            assert_eq!(
                s.service_cable(n(2), idle, |_| false).unwrap(),
                Receive::Blocked
            );
            output(&mut s, n(3), idle, slot(remote_id, 2, &[]));
            link.offer_dock(n(3), &mut s).unwrap();
            s.service_cable(n(4), press, |_| panic!()).unwrap();
            assert_eq!(s.wake_in_ms(n(4), false), Some(4));
            output(&mut s, n(8), press, slot(local_id, HAS_KEYS, &press));
            transaction(&mut link, &mut s, n(9), write, 0x8002, &[0, 0], |f| {
                remote.receive_rf(f.payload).unwrap()
            });
            remote_report(&mut link, &mut s, n(10), pipe, &mut remote, idle);
            output(&mut s, n(10), press, slot(remote_id, HAS_KEYS, &idle));
            remote
                .half
                .battery_event(Frame {
                    command: 0x4022,
                    payload: &[1],
                })
                .unwrap();
            remote_report(&mut link, &mut s, n(10), pipe, &mut remote, idle);
            output(&mut s, n(10), press, slot(remote_id, 41, &[1]));
            let _ = s.repaint();
            let lights = slot(8, 20, &[48, 32, 0, 0]);
            assert!(!s.receive_cable(n(10), &lights, |_| false).unwrap());
            assert!(s.repaint().is_none());
            assert!(link.dock_cable(n(10), &mut s, &lights).unwrap());
            assert!(s.repaint().is_some());
            assert!(s.repaint().is_none());
            transaction(&mut link, &mut s, n(11), write, 0x8002, &[0, 0], |f| {
                remote.receive_rf(f.payload).unwrap()
            });
            assert!(remote.scan(n(11), press).is_none());
            remote_report(&mut link, &mut s, n(16), pipe, &mut remote, press);
            for ms in 16..18 {
                assert_eq!(
                    s.service_cable(n(ms), idle, |_| false).unwrap(),
                    Receive::Blocked
                );
            }
            output(&mut s, n(18), idle, slot(remote_id, HAS_KEYS, &press));
            output(&mut s, n(20), idle, slot(local_id, HAS_KEYS, &idle));
            reply(&mut s, n(20), 0x4013, &[pipe]);
            assert_eq!(
                s.service_cable(n(20), idle, |_| false).unwrap(),
                Receive::Blocked
            );
            output(&mut s, n(21), idle, slot(remote_id, 3, &[]));
            output(&mut s, n(23), idle, slot(local_id, HAS_KEYS, &idle));
            assert_eq!(s.wake_in_ms(n(23), true), Some(250));
        }
        reply(&mut s, t(104), 0x4012, &[pipe]);
        link.offer_dock(t(104), &mut s).unwrap();
        link.complete(&[2, 0x84], |_| panic!()).unwrap();
        assert_eq!(s.wake_in_ms(t(104), false), Some(200));
        assert_eq!(s.wake_in_ms(t(303), false), Some(1));
        assert_eq!(
            link.offer_dock(t(304), &mut s).unwrap(),
            StartupState::Blocked
        );
        link.retry();
        link.complete(&[2, 0x82], |_| panic!()).unwrap();
        assert_eq!(link.transfer(), Transfer::Idle);
        s.service_cable(t(305), press, |_| panic!()).unwrap();
        output(&mut s, t(309), press, slot(local_id, HAS_KEYS, &press));
        link.offer_dock(t(310), &mut s).unwrap();
        for status in [0x82, 0x82, 0x82] {
            link.complete(&[2, status], |_| panic!()).unwrap();
        }
        assert_eq!(link.transfer(), Transfer::Idle);
        let mut remote = Peer::new(other);
        link.offer_dock(t(311), &mut s).unwrap();
        transaction(&mut link, &mut s, t(312), write, 0x8002, &[0, 0], |f| {
            remote.receive_rf(f.payload).unwrap()
        });
        remote_report(&mut link, &mut s, t(313), pipe, &mut remote, idle);
        output(&mut s, t(314), press, slot(remote_id, 2, &[]));
        assert_eq!(
            s.service_radio(t(315), |f| f.command == write),
            StartupState::Ready
        );
        assert_eq!(
            link.offer_dock(t(515), &mut s).unwrap(),
            StartupState::TimedOut
        );
        assert!(
            s.accept_radio(
                t(516),
                Frame {
                    command: 0x8002,
                    payload: &[0, 0]
                }
            )
            .is_err()
        );
        assert!(
            s.accept_radio(
                t(517),
                Frame {
                    command: 0x4001,
                    payload: &[1]
                }
            )
            .is_err()
        );
        assert_eq!(
            link.offer_dock(t(517), &mut s).unwrap(),
            StartupState::TimedOut
        );
        reply(&mut s, t(518), 0x4001, &[]);
        assert_eq!(
            link.offer_dock(t(518), &mut s).unwrap(),
            StartupState::WaitMs(1)
        );
        output(&mut s, t(518), press, slot(remote_id, 3, &[]));
        setup(&mut link, &mut s, t(519), pipe);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn start() -> ! {
        for side in [Side::Left, Side::Right] {
            for base in [0, u32::MAX - 20] {
                exercise(side, base);
            }
        }
        exit(0)
    }
    fn exit(status: u32) -> ! {
        let args = [0x20026u32, status];
        unsafe {
            core::arch::asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn))
        }
    }
    #[panic_handler]
    fn panic(info: &core::panic::PanicInfo) -> ! {
        exit(info.location().map_or(1, |l| l.line().min(255)))
    }
}
