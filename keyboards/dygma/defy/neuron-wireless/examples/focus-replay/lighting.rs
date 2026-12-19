use super::*;
use core::cell::Cell;
use dygma_protocol::spi::MAX_TRANSFER;
use dygma_split_link::wired::Port;
use typing::Half;

#[path = "../spis-replay/lighting.rs"]
mod protocol;
use protocol::Phase;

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
