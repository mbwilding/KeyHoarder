use core::{
    pin::pin,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use dygma_neuron_wireless::vbus::{PowerEvents, PowerStatus, Publish, StartupVbus};
use embassy_nrf::usb::vbus_detect::{SoftwareVbusDetect, VbusDetect};

static WOKEN: AtomicBool = AtomicBool::new(false);

fn wake(_: *const ()) {
    WOKEN.store(true, Ordering::Relaxed);
}

const RAW: RawWaker = RawWaker::new(
    core::ptr::null(),
    &RawWakerVTable::new(|_| RAW, wake, wake, |_| {}),
);

pub fn run() {
    // No pointer is dereferenced. All clones signal the same static flag.
    let waker = unsafe { Waker::from_raw(RAW) };
    let mut cx = Context::from_waker(&waker);
    reconnect(&mut cx);
    pullup(&mut cx);
    delayed_power(&mut cx);
    for bits in 0..8 {
        let flags = PowerEvents {
            removed: bits & 1 != 0,
            detected: bits & 2 != 0,
            ready: bits & 4 != 0,
        };
        for present in [false, true] {
            for output in [false, true] {
                let removed = AtomicBool::new(false);
                let detector = SoftwareVbusDetect::new(true, false);
                let mut bus = &detector;
                let mut wait = pin!(bus.wait_power_ready());
                assert!(wait.as_mut().poll(&mut cx).is_pending());
                WOKEN.store(false, Ordering::Relaxed);
                let mut ack = None;
                let status = flags.handle(
                    &removed,
                    |seen| {
                        assert_eq!(removed.load(Ordering::Relaxed), flags.removed);
                        ack = Some(seen);
                    },
                    || PowerStatus::new(present, output),
                );
                assert_eq!(ack, (bits != 0).then_some(flags));
                if let Some(status) = status {
                    status.publish(&detector);
                }
                assert_eq!(WOKEN.load(Ordering::Relaxed), bits != 0);
                let expected = match (bits, present, output) {
                    (0, _, _) | (_, true, false) => Poll::Pending,
                    (_, false, _) => Poll::Ready(Err(())),
                    (_, true, true) => Poll::Ready(Ok(())),
                };
                assert_eq!(wait.as_mut().poll(&mut cx), expected);
            }
        }
    }
}

fn reconnect(cx: &mut Context<'_>) {
    let detector = SoftwareVbusDetect::new(true, false);
    let removed = AtomicBool::new(false);
    let mut bus = StartupVbus::new(&detector, &removed, || PowerStatus::new(true, true));
    for _ in 0..2 {
        assert!(bus.is_usb_detected());
        {
            let mut wait = pin!(bus.wait_power_ready());
            assert!(wait.as_mut().poll(cx).is_pending());
            PowerStatus::new(false, true).publish(&detector);
            assert_eq!(wait.as_mut().poll(cx), Poll::Ready(Err(())));
        }
        PowerStatus::new(true, false).publish(&detector);
        assert!(!bus.is_usb_detected());
        assert!(bus.is_usb_detected());
        {
            let mut wait = pin!(bus.wait_power_ready());
            assert!(wait.as_mut().poll(cx).is_pending());
            assert!(wait.as_mut().poll(cx).is_pending());
            PowerStatus::new(true, true).publish(&detector);
            assert_eq!(wait.as_mut().poll(cx), Poll::Ready(Ok(())));
        }
        assert!(bus.is_usb_detected());
        PowerStatus::new(true, false).publish(&detector);
    }
}

fn pullup(cx: &mut Context<'_>) {
    let detector = SoftwareVbusDetect::new(true, true);
    let removed = AtomicBool::new(false);
    let live = core::cell::Cell::new(false);
    let mut bus = StartupVbus::new(&detector, &removed, || {
        PowerStatus::new(live.get(), live.get())
    });
    assert!(bus.is_usb_detected());
    assert_eq!(pin!(bus.wait_power_ready()).poll(cx), Poll::Ready(Err(())));
    for _ in 0..64 {
        assert!(!bus.is_usb_detected());
    }
    live.set(true);
    assert!(bus.is_usb_detected());
    for edge in [false, true] {
        retry(&mut bus, cx);
        live.set(edge);
        removed.store(edge, Ordering::Relaxed);
        assert!(!bus.is_usb_detected());
        live.set(true);
        assert!(bus.is_usb_detected());
    }
    retry(&mut bus, cx);
    assert!(bus.is_usb_detected());
}

fn retry(bus: &mut impl VbusDetect, cx: &mut Context<'_>) {
    let mut wait = pin!(bus.wait_power_ready());
    WOKEN.store(false, Ordering::Relaxed);
    assert!(wait.as_mut().poll(cx).is_pending());
    assert!(WOKEN.load(Ordering::Relaxed));
    assert_eq!(wait.as_mut().poll(cx), Poll::Ready(Ok(())));
}

fn delayed_power(cx: &mut Context<'_>) {
    for outage in [false, true] {
        let detector = SoftwareVbusDetect::new(true, true);
        let removed = AtomicBool::new(false);
        let live = core::cell::Cell::new(PowerStatus::new(true, false));
        let mut bus = StartupVbus::new(&detector, &removed, || live.get());
        assert!(bus.is_usb_detected());
        let mut wait = pin!(bus.wait_power_ready());
        WOKEN.store(false, Ordering::Relaxed);
        for _ in 0..32 {
            assert!(wait.as_mut().poll(cx).is_pending());
        }
        assert!(!WOKEN.load(Ordering::Relaxed));
        removed.store(outage, Ordering::Relaxed);
        live.set(PowerStatus::new(true, true));
        live.get().publish(&detector);
        assert!(WOKEN.load(Ordering::Relaxed));
        assert_eq!(
            wait.as_mut().poll(cx),
            Poll::Ready(if outage { Err(()) } else { Ok(()) })
        );
    }
}
