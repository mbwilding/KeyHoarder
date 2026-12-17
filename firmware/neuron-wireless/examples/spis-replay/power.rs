use core::{
    pin::pin,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use embassy_nrf::usb::vbus_detect::{SoftwareVbusDetect, VbusDetect};
use neuron_wireless::vbus::{PowerEvents, PowerStatus};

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
