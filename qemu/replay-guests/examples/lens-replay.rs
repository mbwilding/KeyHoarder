#![no_std]
#![no_main]

#[path = "spis-replay/frames.rs"]
mod frames;
#[path = "spis-replay/usb.rs"]
mod usb;

use core::{
    cell::Cell,
    future::poll_fn,
    hint::black_box,
    panic::PanicInfo,
    pin::pin,
    sync::atomic::Ordering::Relaxed,
    task::{Context, Poll, Waker},
};
#[path = "spis-replay/irq.rs"]
mod irq;
#[path = "spis-replay/traffic.rs"]
mod traffic;
use dygma_neuron_wireless::{
    Events, Usb,
    bridge::{Bridge, Socket},
};
use dygma_protocol::HAS_KEYS;
use embassy_nrf::interrupt::{self, InterruptExt};
use irq::{LATE_ONE, ONE, TWO};
use traffic::{Power, line};
use usb::{DriverMock, Traffic};

#[inline(never)]
fn begin() {
    black_box(1);
}
#[inline(never)]
fn arm_one() {
    black_box(2);
}
#[inline(never)]
fn arm_two() {
    black_box(3);
}
#[inline(never)]
fn usb_poll() {
    black_box(4);
}
#[inline(never)]
fn finish() {
    black_box(5);
}
#[inline(never)]
fn success() {
    black_box(6);
}

struct Half<'a> {
    first: bool,
    frame: &'a Cell<&'a [u8]>,
}

impl Socket for Half<'_> {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        black_box(tx);
        let flag = if self.first {
            arm_one();
            &ONE
        } else {
            arm_two();
            &TWO
        };
        if self.frame.get().len() == 34 {
            assert_eq!(tx, [2, 0x80]);
        }
        poll_fn(|_| {
            if !flag.swap(false, Relaxed) {
                return Poll::Pending;
            }
            let frame = self.frame.get();
            rx[..frame.len()].copy_from_slice(frame);
            Poll::Ready(Some(frame.len()))
        })
        .await
    }
}

#[cortex_m_rt::entry]
fn main() -> ! {
    irq::init();
    for reverse in [false, true] {
        let phases = if reverse {
            [540, 580, 620]
        } else {
            [500, 540, 580]
        };
        scenario(reverse, false, phases[0]);
        for reload in phases {
            scenario(reverse, true, reload);
        }
    }
    success();
    cortex_m::peripheral::SCB::sys_reset()
}

#[inline(never)]
fn scenario(reverse: bool, compact: bool, reload: u32) {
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
        [1, 2].map(|id| [0, 1, 2, 3].map(|bit| frames::frame(id, HAS_KEYS, &[bit, 0, 0, 0, 0], 1)));
    let left = Cell::new(&[][..]);
    let right = Cell::new(&[][..]);
    let mut sockets = pin!(bridge.run(
        Half {
            first: true,
            frame: &left
        },
        Half {
            first: false,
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
    const PREFIX: &[u8] = b"keymap.custom 54114 54113 0 0 0 0 0 0 0 0 0 0 0 0 0 17451";
    static KEYS: [u8; PREFIX.len() + 784 * 6 + 1] = line(PREFIX, b" 65535");
    for input in [&KEYS[..], b"keymap.onlyCustom 1\n"] {
        traffic.input.set(input);
        traffic.replies.set(0);
        for _ in 0..160 {
            assert!(transport.as_mut().poll(&mut cx).is_pending());
            if traffic.replies.get() == 1 {
                break;
            }
        }
        assert_eq!(traffic.replies.get(), 1);
    }
    LATE_ONE.store(reverse, Relaxed);
    let mut request = |input: &'static [u8], expected: usize, turns: usize| {
        traffic.input.set(input);
        traffic.output_len.set(0);
        traffic.replies.set(0);
        let mut sent = 0;
        for turn in 0..300 {
            if turn % 2 == 0 {
                left.set(&[2, 1]);
                right.set(&[2, 1]);
            } else {
                let bit = usize::from(turn <= 17 && turn % 4 == 1);
                let extra = if turn <= 17 { 2 } else { 0 };
                left.set(&matrices[0][bit + extra][..34]);
                right.set(&matrices[1][bit][..34]);
            }
            if turn == 17 {
                irq::schedule(reload);
                begin();
                if reverse {
                    interrupt::GPIOTE.pend();
                } else {
                    interrupt::TWISPI1.pend();
                }
            } else {
                ONE.store(true, Relaxed);
                TWO.store(true, Relaxed);
            }
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            if turn == 17 {
                usb_poll();
            }
            traffic.pause_lens.set(turn < 20 && (compact || turn >= 7));
            assert!(transport.as_mut().poll(&mut cx).is_pending());
            if turn == 17 {
                finish();
            }
            assert!(!ONE.load(Relaxed) && !TWO.load(Relaxed));
            if let Some(report) = traffic.lens.take() {
                let [kind, value] = expected_event(reverse, compact, sent);
                let mut wanted = [0; 64];
                wanted[..4].copy_from_slice(&[5, 0xaa, kind, value]);
                assert_eq!(report, wanted);
                sent += 1;
            }
            if traffic.replies.get() == expected / 64 + 1 {
                assert_eq!(turn + 1, turns);
                assert_eq!(sent, if compact { 8 } else { 22 });
                assert_eq!(traffic.output_len.get(), expected);
                assert!(traffic.input.get().is_empty());
                assert_eq!(traffic.reports.get(), 4);
                // Finish an outstanding grant, then restore first preference to socket one.
                if turn % 2 == 0 {
                    left.set(&matrices[0][0][..34]);
                    right.set(&matrices[1][0][..34]);
                    ONE.store(true, Relaxed);
                    TWO.store(true, Relaxed);
                    assert!(sockets.as_mut().poll(&mut cx).is_pending());
                }
                for frame in [&[2, 1][..], &matrices[1][0][..34]] {
                    right.set(frame);
                    TWO.store(true, Relaxed);
                    assert!(sockets.as_mut().poll(&mut cx).is_pending());
                }
                return;
            }
        }
        panic!();
    };
    static COLOURS: [u8; 13 + 1780 * 3] = line(b"colormap.map", b" 15");
    static MACROS: [u8; 11 + 2048 * 4] = line(b"macros.map", b" 255");
    request(&COLOURS, 5, 170);
    request(b"colormap.map\n", 1780 * 3 + 5, 85);
    request(&MACROS, 5, 259);
    request(b"macros.map\n", 2048 * 4 + 5, 130);
}

fn expected_event(reverse: bool, compact: bool, index: usize) -> [u8; 2] {
    let hold = [4, 2];
    let tap = [3, 1];
    let layer = [2, 1];
    let release = [4, 0];
    let base = [2, 0];
    let up = [3, 0];
    let prefix = if compact { 3 } else { 17 };
    if index < prefix {
        return match index {
            0 => hold,
            1 => tap,
            2 if compact && !reverse => base,
            2 if compact => release,
            _ => [layer, release, base, hold][(index - 2) % 4],
        };
    }
    if reverse {
        [layer, hold, base, release, up][index - prefix]
    } else {
        [hold, layer, release, up, base][index - prefix]
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}
