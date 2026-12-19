use super::*;
use core::cell::Cell;
use dygma_protocol::HAS_KEYS;
use typing::Half;

#[inline(never)]
fn turn_done() {
    black_box(13);
}

#[inline(never)]
fn lens_sent() {
    black_box(14);
}

pub(super) fn run() {
    for late in [false, true] {
        scenario(late, false, 0);
        for pause in [0, 12, 36] {
            scenario(late, true, pause);
        }
    }
}

#[inline(never)]
fn scenario(late: bool, enabled: bool, pause: usize) {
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
    let matrices =
        [1, 2].map(|id| [0, 1].map(|bit| frames::frame(id, HAS_KEYS, &[bit, 0, 0, 0, 0], 1)));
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
    const PREFIX: &[u8] = b"keymap.custom 54114 0 0 0 0 0 0 0 0 0 0 0 0 0 0 17451";
    static KEYS: [u8; PREFIX.len() + 784 * 2 + 1] = line(PREFIX, b" 0");
    static EMPTY: [u8; 14 + 800 * 2] = line(b"keymap.custom", b" 0");
    let map: &[u8] = if enabled { &KEYS } else { &EMPTY };
    for input in [map, b"keymap.onlyCustom 1\n"] {
        traffic.input.set(input);
        traffic.replies.set(0);
        for _ in 0..64 {
            assert!(transport.as_mut().poll(&mut cx).is_pending());
            if traffic.replies.get() == 1 {
                break;
            }
        }
        assert_eq!(traffic.replies.get(), 1);
    }
    let mut data = false;
    let mut request = |input: &'static [u8], expected: usize| {
        traffic.input.set(input);
        traffic.output_len.set(0);
        traffic.replies.set(0);
        let mut edges = 0;
        let mut sent = 0;
        begin();
        for turn in 0..300 {
            let pressed = edges < 12 && edges % 2 == 0;
            for (frame, options) in [(&left, &matrices[0]), (&right, &matrices[1])] {
                frame.set(if data {
                    &options[usize::from(pressed)][..34]
                } else {
                    &[2, 1]
                });
            }
            edges += usize::from(data);
            data = !data;
            traffic.pause_lens.set(turn < pause);
            let before = traffic.replies.get();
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
            turn_done();
            assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            if let Some(report) = traffic.lens.take() {
                lens_sent();
                assert!(enabled && turn >= pause);
                // One blocked write survives compaction of the next 17 events into two.
                let index = if pause == 36 && sent > 0 {
                    sent + 15
                } else {
                    sent
                };
                let [kind, value] = [[4, 2], [2, 1], [4, 0], [2, 0]][index % 4];
                let mut wanted = [0; 64];
                wanted[..4].copy_from_slice(&[5, 0xaa, kind, value]);
                assert_eq!(report, wanted);
                sent += 1;
            }
            if traffic.replies.get() != before {
                packet();
                assert_eq!(traffic.replies.get(), before + 1);
            }
            if traffic.replies.get() == expected / 64 + 1 {
                assert_eq!(traffic.output_len.get(), expected);
                assert!(traffic.input.get().is_empty());
                assert_eq!(traffic.reports.get(), 4);
                assert_eq!(
                    sent,
                    if !enabled {
                        0
                    } else if pause == 36 {
                        9
                    } else {
                        24
                    }
                );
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
}
