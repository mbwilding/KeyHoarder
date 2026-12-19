#[path = "../../../../keyboards/dygma/defy/neuron-wireless/src/power/mask.rs"]
mod mask;

use super::*;
use dygma_neuron_wireless::vbus::{PowerEvents, PowerStatus, Publish, SessionPower};
use embassy_nrf::{
    interrupt::{self, InterruptExt, Priority},
    usb::vbus_detect::SoftwareVbusDetect,
};

static ONE: AtomicBool = AtomicBool::new(false);
static TWO: AtomicBool = AtomicBool::new(false);
static POWER: AtomicBool = AtomicBool::new(false);

#[cortex_m_rt::interrupt]
fn TWISPI1() {
    ONE.store(true, Ordering::Relaxed);
}

// IRQ 6 stands in for SPI2 because this emulator did not deliver IRQ 35.
#[cortex_m_rt::interrupt]
fn GPIOTE() {
    TWO.store(true, Ordering::Relaxed);
}

#[cortex_m_rt::interrupt]
fn CLOCK_POWER() {
    POWER.store(true, Ordering::Relaxed);
}

#[inline(never)]
fn inject() {
    black_box(11);
}

#[inline(never)]
fn complete() {
    black_box(12);
}

struct Completion(&'static AtomicBool);

impl Socket for Completion {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        black_box(tx);
        armed();
        poll_fn(|_| {
            if self.0.swap(false, Ordering::Relaxed) {
                rx[..2].fill(0xff);
                Poll::Ready(Some(2))
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

struct Configuration {
    global: bool,
    pending: bool,
    calls: Cell<usize>,
    detector: SoftwareVbusDetect,
    removed: AtomicBool,
}

impl SessionPower for Configuration {
    fn begin_session(&self) -> bool {
        let service = || {
            if self.calls.get() == 0 {
                inject();
                interrupt::TWISPI1.pend();
                interrupt::GPIOTE.pend();
            }
            if self.pending {
                interrupt::CLOCK_POWER.pend();
            }
            let flags = black_box(PowerEvents {
                removed: self.pending,
                detected: self.pending,
                ready: self.pending,
            });
            let live = || black_box(PowerStatus::new(true, true));
            if let Some(status) = flags.handle(
                &self.removed,
                |seen| {
                    black_box(seen);
                },
                live,
            ) {
                status.publish(&self.detector);
            }
            self.removed.store(false, Ordering::Relaxed);
            live().present
        };
        let online = if self.global {
            cortex_m::interrupt::free(|_| service())
        } else {
            mask::with_power_masked(service)
        };
        self.calls.set(self.calls.get() + 1);
        online
    }

    fn take_removal(&self) -> bool {
        self.removed.swap(false, Ordering::Relaxed)
    }
}

fn replay(global: bool, pending: bool, count: usize) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    connect(&bridge);
    let traffic = Traffic::default();
    let power = Configuration {
        global,
        pending,
        calls: Cell::new(0),
        detector: SoftwareVbusDetect::new(true, true),
        removed: AtomicBool::new(false),
    };
    let mut usb = Usb::new([0; 2], &events, &power);
    let mut runtime = pin!(join(
        bridge.run(Completion(&ONE), Completion(&TWO), || 1),
        usb.run(DriverMock {
            traffic: &traffic,
            next_in: 0
        })
    ));
    let seen = traffic::events().0;
    let mut poll = || {
        traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
        assert!(
            runtime
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        )
    };
    for _ in 0..6 {
        poll();
    }
    poll();
    assert_eq!(traffic::events(), (seen + 1, Some(Event::Layer(0))));

    traffic.configurations.set(count);
    poll();
    assert_eq!(traffic.accepted.get(), 1);
    assert!(ONE.load(Ordering::Relaxed) && TWO.load(Ordering::Relaxed));
    poll();
    for expected in 3..=count {
        assert_eq!(traffic.accepted.get(), expected - 1);
        poll();
    }
    complete();
    assert_eq!(traffic.accepted.get(), count);
    assert_eq!(power.calls.get(), count);
    assert!(events.online());
    assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
    assert_eq!(POWER.swap(false, Ordering::Relaxed), pending);
}

pub(super) fn run() {
    let irq = interrupt::CLOCK_POWER;
    irq.disable();
    mask::with_power_masked(|| assert!(!irq.is_enabled()));
    assert!(!irq.is_enabled());
    for line in [irq, interrupt::TWISPI1, interrupt::GPIOTE] {
        line.set_priority(Priority::P6);
        // The replay binds these vectors to the three flags above.
        unsafe { line.enable() };
    }
    for global in [true, false] {
        for pending in [false, true] {
            for count in [1, 8, 32] {
                replay(global, pending, count);
            }
        }
    }
}
