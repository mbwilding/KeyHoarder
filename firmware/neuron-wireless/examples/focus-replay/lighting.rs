use super::*;
use core::cell::Cell;
use defy_core::wired::Port;
use defy_protocol::{Packet, spi::MAX_TRANSFER};
use typing::Half;

#[derive(Clone, Copy)]
enum Phase {
    Status,
    Grant,
    Data,
    Send,
    Wait,
    Retry,
    Confirm,
}

impl Phase {
    fn next(self, reply: &[u8], seen: &mut u32) -> Self {
        match (self, reply) {
            (Self::Status, [2, 0x85]) => Self::Grant,
            (Self::Status, [2, 0x82]) => Self::Send,
            (Self::Grant, [2, 0x85]) => Self::Data,
            (Self::Data, [34, 3, slot @ ..]) => {
                let p = Packet::from_spi_slot(slot.try_into().unwrap()).unwrap();
                assert_eq!(p.device, 5);
                assert_eq!(p.more, p.command != 21);
                match p.command {
                    20 => assert_eq!(p.payload, [255, 255, 0, 1]),
                    21 => assert_eq!(p.payload, [0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 0, 0]),
                    23 => {
                        assert!(matches!(
                            (p.payload[0], p.payload.len()),
                            (0 | 6, 25) | (12, 17)
                        ));
                        assert!(p.payload[1..].iter().all(|&b| b == 0));
                    }
                    24 | 25 => {
                        let layer = p.payload[0];
                        assert!(layer < 10);
                        let len = if p.command == 24 { 19 } else { 28 };
                        assert_eq!(p.payload.len(), len);
                        let pair = p.payload[1];
                        assert!(matches!(pair, 0 | 255));
                        assert!(p.payload[1..len - 1].iter().all(|&b| b == pair));
                        assert_eq!(p.payload[len - 1], pair & 15);
                        if pair == 255 {
                            *seen |= 1 << (layer + 10 * (p.command - 24));
                        }
                    }
                    _ => panic!(),
                }
                Self::Status
            }
            (Self::Send, [2, 0x82 | 0x85]) => Self::Wait,
            (Self::Wait, [2, 0x80]) => Self::Retry,
            (Self::Retry, [2, 0x80]) => Self::Confirm,
            (Self::Confirm, [2, 0x80]) => Self::Status,
            _ => panic!(),
        }
    }

    fn mosi(self, retry: &[u8]) -> &[u8] {
        match self {
            Self::Grant => &[2, 2],
            Self::Data => &[0xff; 34],
            Self::Send => &[2, 1],
            Self::Retry => &retry[..34],
            _ => &[0xff; 2],
        }
    }
}

pub(super) fn run() {
    for late in [false, true] {
        for pause in [false, true] {
            scenario(late, pause);
        }
    }
}

#[inline(never)]
fn scenario(late: bool, pause: bool) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic::default();
    let mut usb = Usb::new([0; 2], &events, &Power);
    let mut transport = pin!(usb.run(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let retries = [1, 2].map(|id| frames::frame(id, 28, &[], 1));
    let left = Cell::new(&[][..]);
    let right = Cell::new(&[][..]);
    let mut sockets = pin!(bridge.run(
        Half {
            ready: &ONE,
            frame: &left
        },
        Half {
            ready: &TWO,
            frame: &right
        },
        || 1,
    ));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..6 {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    assert!(traffic.initial_layer.get());
    let mut phase = Phase::Status;
    let mut seen = 0;
    let mut request = |input: &'static [u8], expected: usize| {
        traffic.input.set(input);
        traffic.output_len.set(0);
        traffic.replies.set(0);
        let mut blocked = if pause { 8 } else { 0 };
        begin();
        for _ in 0..512 {
            let mut first = [0; MAX_TRANSFER];
            let mut second = [0; MAX_TRANSFER];
            let len = bridge.response(Port::One, &mut first);
            assert_eq!(bridge.response(Port::Two, &mut second), len);
            assert_eq!(first[..len], second[..len]);
            left.set(phase.mosi(&retries[0]));
            right.set(phase.mosi(&retries[1]));
            let before = traffic.replies.get();
            traffic.pause.set(blocked > 0);
            match phase {
                Phase::Grant => read_grant(),
                Phase::Data => read_data(),
                _ => other(),
            }
            phase = phase.next(&first[..len], &mut seen);
            inject();
            interrupt::TWISPI1.pend();
            interrupt::GPIOTE.pend();
            if !late {
                assert!(sockets.as_mut().poll(&mut cx).is_pending());
            }
            usb_poll();
            assert!(transport.as_mut().poll(&mut cx).is_pending());
            if late {
                assert!(sockets.as_mut().poll(&mut cx).is_pending());
            }
            assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            if blocked > 0 && !traffic.pause.get() {
                assert_eq!(traffic.replies.get(), before);
                blocked -= 1;
            }
            if traffic.replies.get() != before {
                packet();
                assert_eq!(traffic.replies.get(), before + 1);
            }
            if traffic.replies.get() == expected / 64 + 1 {
                assert_eq!(traffic.output_len.get(), expected);
                assert!(traffic.input.get().is_empty());
                assert_eq!(blocked, 0);
                finish();
                return;
            }
        }
        panic!();
    };
    static COLOURS: [u8; 13 + 1780 * 3] = line(b"colormap.map", b" 15");
    static MACROS: [u8; 11 + 2048 * 4] = line(b"macros.map", b" 255");
    request(&COLOURS, 5);
    request(b"colormap.map\n", 1780 * 3 + 5);
    request(&MACROS, 5);
    request(b"macros.map\n", 2048 * 4 + 5);
    assert_eq!(seen, (1 << 20) - 1);
}
