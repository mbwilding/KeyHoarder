#![no_std]
#![no_main]

#[path = "spis-replay/frames.rs"]
mod frames;
#[path = "spis-replay/irq.rs"]
mod irq;
#[path = "spis-replay/lighting.rs"]
mod lighting;
#[path = "spis-replay/traffic.rs"]
mod traffic;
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
use dygma_neuron_wireless::{
    Events, Usb,
    bridge::{Bridge, Socket},
};
use dygma_protocol::HAS_KEYS;
use embassy_nrf::interrupt::{self, InterruptExt};
use irq::{LATE_ONE, ONE, TWO};
use lighting::Phase;
use traffic::{Power, line};
use usb::{DriverMock, Traffic};

macro_rules! marker {
    ($name:ident,$id:literal) => {
        #[inline(never)]
        fn $name() {
            black_box($id);
        }
    };
}
marker!(begin, 1);
marker!(key_slot, 2);
marker!(read_grant, 3);
marker!(read_data, 4);
marker!(other, 5);
marker!(arm_one, 6);
marker!(arm_two, 7);
marker!(usb_poll, 8);
marker!(usb_done, 9);
marker!(turn_done, 10);
marker!(finish, 11);
marker!(success, 12);

struct Half<'a> {
    first: bool,
    frame: Cell<&'a [u8]>,
    reply: Cell<[u8; 34]>,
}

impl Socket for &Half<'_> {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        let flag = if self.first {
            arm_one();
            &ONE
        } else {
            arm_two();
            &TWO
        };
        let mut reply = [0; 34];
        reply[..tx.len()].copy_from_slice(tx);
        self.reply.set(reply);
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

#[derive(Clone, Copy)]
enum Arrival {
    Paired,
    DuringLight,
    BeforeUsb,
    DuringUsb,
}

#[cortex_m_rt::entry]
fn main() -> ! {
    irq::init();
    for key_first in [true, false] {
        for arrival in [
            Arrival::Paired,
            Arrival::DuringLight,
            Arrival::BeforeUsb,
            Arrival::DuringUsb,
        ] {
            scenario(key_first, arrival);
        }
    }
    success();
    cortex_m::peripheral::SCB::sys_reset()
}

#[inline(never)]
fn scenario(key_first: bool, arrival: Arrival) {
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
    let key_id = if key_first { 1 } else { 2 };
    let keys = [0, 1].map(|b| frames::frame(key_id, HAS_KEYS, &[b, 0, 0, 0, 0], 1));
    let retry = frames::frame(3 - key_id, 28, &[], 1);
    let [one, two] = [true, false].map(|first| Half {
        first,
        frame: Cell::new(&[][..]),
        reply: Cell::new([0; 34]),
    });
    let (key, light, key_irq, light_irq) = if key_first {
        (&one, &two, interrupt::TWISPI1, interrupt::GPIOTE)
    } else {
        (&two, &one, interrupt::GPIOTE, interrupt::TWISPI1)
    };
    LATE_ONE.store(key_first, Relaxed);
    let mut sockets = pin!(bridge.run_with_housekeeping(&one, &two, || 1, |_, _| {}));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..6 {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    static MAP: [u8; 14 + 800 * 2] = line(b"keymap.custom", b" 4");
    for input in [&MAP[..], b"keymap.onlyCustom 1\n"] {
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
    assert_eq!(traffic.reports.get(), 4);
    assert!(traffic.initial_layer.get());
    let mut phase = Phase::Status;
    let mut seen = 0;
    let mut turn = 0usize;
    let mut request = |input: &'static [u8], expected: usize, turns: usize| {
        traffic.input.set(input);
        traffic.output_len.set(0);
        traffic.replies.set(0);
        begin();
        for i in 0..turns {
            let k = turn % 5;
            let reply = key.reply.get();
            match k {
                0 | 1 => assert!(matches!(reply[..2], [2, 0x82 | 0x85])),
                _ => assert_eq!(reply[..2], [2, 0x80]),
            }
            key.frame.set(match k {
                1 => &[2, 1],
                3 => {
                    key_slot();
                    &keys[1 - turn / 5 % 2][..34]
                }
                _ => &[0xff; 2],
            });
            light.frame.set(phase.mosi(&retry));
            let reply = light.reply.get();
            let reload = match phase {
                Phase::Grant => {
                    read_grant();
                    180
                }
                Phase::Data => {
                    read_data();
                    60
                }
                _ => {
                    other();
                    60
                }
            };
            phase = phase.next(&reply[..usize::from(reply[0])], &mut seen);
            if matches!(arrival, Arrival::DuringLight) {
                irq::schedule(reload);
            }
            light_irq.pend();
            if matches!(arrival, Arrival::Paired) {
                key_irq.pend();
            }
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
            match arrival {
                Arrival::BeforeUsb => key_irq.pend(),
                Arrival::DuringUsb => irq::schedule(40),
                _ => {}
            }
            usb_poll();
            assert!(transport.as_mut().poll(&mut cx).is_pending());
            usb_done();
            let late = matches!(arrival, Arrival::BeforeUsb | Arrival::DuringUsb);
            if late {
                assert!(sockets.as_mut().poll(&mut cx).is_pending());
            }
            turn_done();
            assert!(!ONE.load(Relaxed) && !TWO.load(Relaxed));
            assert_eq!(traffic.output_len.get() == expected, i + 1 == turns);
            let edges = turn / 5 + usize::from(k >= 3 + usize::from(late));
            assert_eq!(traffic.reports.get(), 4 + edges);
            let mut wanted = [0; 30];
            wanted[0] = 1;
            wanted[2] = ((edges % 2) as u8) << 4;
            assert_eq!(traffic.keyboard.get(), wanted);
            turn += 1;
        }
        assert_eq!(traffic.output_len.get(), expected);
        assert_eq!(traffic.replies.get(), expected / 64 + 1);
        assert!(traffic.input.get().is_empty());
        finish();
    };
    static COLOURS: [u8; 13 + 1780 * 3] = line(b"colormap.map", b" 15");
    static MACROS: [u8; 11 + 2048 * 4] = line(b"macros.map", b" 255");
    request(&COLOURS, 5, 170);
    request(b"colormap.map\n", 1780 * 3 + 5, 85);
    request(&MACROS, 5, 259);
    request(b"macros.map\n", 2048 * 4 + 5, 130);
    assert_eq!(seen, (1 << 20) - 1);
    // Confirm the last press and send the release outside the measurement.
    assert_eq!(turn % 5, 4);
    for (i, k) in [4, 0, 1, 2, 3, 4].into_iter().enumerate() {
        match k {
            0 | 1 => assert!(matches!(key.reply.get()[..2], [2, 0x82 | 0x85])),
            _ => assert_eq!(key.reply.get()[..2], [2, 0x80]),
        }
        let frame = match k {
            1 => &[2, 1][..],
            3 => &keys[0][..34],
            _ => &[0xff; 2],
        };
        key.frame.set(frame);
        if key_first {
            ONE.store(true, Relaxed);
        } else {
            TWO.store(true, Relaxed);
        }
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(transport.as_mut().poll(&mut cx).is_pending());
        assert_eq!(traffic.reports.get(), 4 + 129 + usize::from(i >= 4));
    }
    assert_eq!(traffic.reports.get(), 4 + 130);
    assert!(!traffic.keys_down.get());
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}
