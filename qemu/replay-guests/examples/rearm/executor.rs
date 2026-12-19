use super::*;
use core::{
    future::poll_fn,
    sync::atomic::{AtomicUsize, Ordering},
};

static POLLS: AtomicUsize = AtomicUsize::new(0);

fn read(side: usize) {
    handoff::receive(side, &[2, 2], false);
    put(PEND, MASK[side]);
}

#[inline(never)]
#[unsafe(no_mangle)]
fn wake_usb() {
    core::hint::black_box(155);
}

pub(crate) fn run(thread: &'static Executor, index: usize) -> ! {
    let first = index % 2;
    let timer = index % 4 >= 2;
    thread.spawner().spawn(traffic_task(index).unwrap());
    unsafe { thread.poll() };
    assert_eq!(POLLS.load(Ordering::Relaxed), 1);
    cortex_m::asm::sev();
    cortex_m::asm::wfe();
    expiry_begin();
    if timer {
        chord::late_socket(first, 512).enable_counter();
    } else {
        read(first);
    }
    let mut empty = 0;
    while POLLS.load(Ordering::Relaxed) < 3 {
        let before = POLLS.load(Ordering::Relaxed);
        cortex_m::asm::wfe();
        unsafe { thread.poll() };
        if before == POLLS.load(Ordering::Relaxed) {
            empty += 1;
            assert!(empty < 256);
        }
    }
    expiry_end();
    unsafe { thread.poll() };
    assert_eq!(POLLS.load(Ordering::Relaxed), 3);
    assert!(!spis::completion_pending());
    for base in BASE {
        assert_eq!(get(base + RELEASE), 1);
    }
    print(format_args!(
        "expiry wake={index} timer={timer} empty={empty} redundant={} config=64",
        index >= 8
    ));
    passed()
}

#[embassy_executor::task]
async fn traffic_task(index: usize) {
    let p = unsafe { embassy_nrf::Peripherals::steal() };
    let one = spis::one(p.TWISPI1, p.P0_03, p.P0_17, p.P0_00, p.P0_20);
    let two = spis::two(p.SPI2, p.P0_02, p.P0_01, p.P1_09, p.P0_11);
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    drain(&bridge);
    let mut sockets = pin!(bridge.run_with_housekeeping(one, two, || 1, |_, _| {}));
    let traffic = Traffic::default();
    let mut device = Usb::new([0; 2], &events, &traffic::Power);
    let mut transport = pin!(device.run(usb::DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut usb = || {
        traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
        assert!(
            transport
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        )
    };
    poll_fn::<(), _>(|cx| {
        let waker = if index >= 4 {
            socket_wake::forwarding(cx.waker())
        } else {
            cx.waker()
        };
        let mut service = || {
            assert!(
                sockets
                    .as_mut()
                    .poll(&mut Context::from_waker(waker))
                    .is_pending()
            )
        };
        let first = index % 2;
        match POLLS.fetch_add(1, Ordering::Relaxed) {
            0 => {
                service();
                traffic::load(traffic::Script::colors());
                for _ in 0..4 {
                    usb();
                }
                assert!(traffic.output_len.get() > 0);
            }
            1 => {
                assert_eq!(socket_wake::take(), index >= 4);
                service();
                assert_eq!(get(BASE[first] + RELEASE), 1);
                assert!(!spis::completion_pending());
                socket_wake::take();
                read(1 - first);
                assert_eq!(socket_wake::pending(), index >= 4);
                if index >= 8 && socket_wake::pending() {
                    service();
                }
                let before = traffic.output_len.get();
                wake_usb();
                usb();
                assert_eq!(traffic.output_len.get(), before + 64);
            }
            2 => {
                assert_eq!(spis::completion_pending(), index < 8);
                service();
            }
            _ => panic!(),
        }
        Poll::Pending
    })
    .await;
}
