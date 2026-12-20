mod configuration;
pub(super) mod multi_actions;
#[path = "traffic.rs"]
mod traffic;
#[path = "usb.rs"]
mod usb;

use super::*;
use config_protocol::{Event, Table};
use core::sync::atomic::{AtomicBool, Ordering};
use dygma_neuron_wireless::Usb;
use embassy_futures::join::join;
use traffic::Script;
use usb::{DriverMock, Traffic};

#[inline(never)]
fn arrival() {
    black_box(6);
}
#[inline(never)]
fn rearmed() {
    black_box(7);
}

struct Late {
    skip: Cell<Option<usize>>,
    received: Cell<bool>,
    data: [u8; MAX_TRANSFER],
}

impl Socket for &Late {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        if self.received.take() {
            rearmed();
            assert_eq!(black_box(tx), [2, 0x80]);
        }
        poll_fn(|cx| match self.skip.get() {
            None => Poll::Pending,
            Some(0) => {
                self.skip.set(None);
                self.received.set(true);
                rx[..34].copy_from_slice(&self.data[..34]);
                Poll::Ready(Some(34))
            }
            Some(n) => {
                self.skip.set(Some(n - 1));
                if n == 1 {
                    arrival();
                    cx.waker().wake_by_ref();
                }
                Poll::Pending
            }
        })
        .await
    }
}

fn boundary(dense: bool) -> usize {
    if dense { 25 } else { 5 }
}

fn scenario(
    reverse: bool,
    dense: bool,
    skip: usize,
    commands: Option<Script>,
    blocked: bool,
    descriptors: usize,
) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    super::connect(&bridge);
    let traffic = Traffic::default();
    let power = Power::default();
    let mut usb = Usb::new([0; 2], &events, &power);
    let mut transport = pin!(usb.run(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..6 {
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    }
    assert_eq!(traffic::take_event(&traffic.event), Some(Event::Layer(0)));
    assert_eq!(traffic.reports.take(), 4);
    for port in [Port::One, Port::Two] {
        bridge.transfer(port, 1, &[2, 1]).unwrap();
    }
    let early = Mock::new();
    let late = Late {
        skip: Cell::new(None),
        received: Cell::new(false),
        data: frame(if reverse { 1 } else { 2 }, HAS_KEYS, &[0, 4, 0, 0, 0], 1),
    };
    let sockets = async {
        if reverse {
            bridge.run(&late, &early, || 2).await
        } else {
            bridge.run(&early, &late, || 2).await
        }
    };
    let mut runtime = pin!(join(sockets, transport));
    let mut poll = || assert!(runtime.as_mut().poll(&mut cx).is_pending());
    poll();
    let down = if dense { [0xff; 5] } else { [1, 0, 0, 0, 0] };
    early.send(&frame(if reverse { 2 } else { 1 }, HAS_KEYS, &down, 4));
    late.skip.set(Some(skip));
    if let Some(script) = commands {
        traffic::load(script);
        traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
    }
    traffic.descriptors.set(descriptors);
    traffic.blocked.set(blocked);
    poll();
    assert_eq!(
        traffic.bytes.get(),
        descriptors.min(1) * dygma_device::defy::usb::REPORT_DESCRIPTOR.len()
    );
    let after_first = (late.skip.get(), traffic.replies.get());
    poll();
    assert_eq!(
        after_first,
        (
            (skip == boundary(dense)).then_some(0),
            usize::from(commands.is_some())
        )
    );
    assert!(late.skip.get().is_none() && !late.received.get());
    assert_eq!(traffic.reports.get() == 0, blocked);
    assert_eq!(traffic.replies.get(), 2 * usize::from(commands.is_some()));
    if commands.is_some() {
        traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
        assert!(traffic::finished(traffic.replies.get()));
    }
    for _ in 2..descriptors {
        poll();
    }
    assert_eq!(traffic.descriptors.get(), 0);
    assert_eq!(
        traffic.bytes.get(),
        descriptors * dygma_device::defy::usb::REPORT_DESCRIPTOR.len()
    );
}

pub fn run() {
    configuration::run();
    // One request whose response spans two frames.
    let commands = Some(Script::default().read(Table::Colors, 64));
    for reverse in [false, true] {
        for dense in [false, true] {
            let boundary = boundary(dense);
            for skip in 1..=boundary {
                scenario(reverse, dense, skip, None, false, 0);
            }
            scenario(reverse, dense, boundary, commands, false, 0);
            scenario(reverse, dense, boundary, commands, true, 0);
            for count in [1, 8] {
                scenario(reverse, dense, boundary, commands, false, count);
            }
        }
    }
}

#[derive(Default)]
struct Power {
    removed: AtomicBool,
    pending: Cell<bool>,
}

impl dygma_neuron_wireless::vbus::SessionPower for Power {
    fn begin_session(&self) -> bool {
        self.pending.set(false);
        self.removed.store(false, Ordering::Relaxed);
        true
    }

    fn take_removal(&self) -> bool {
        let pending = black_box(self.pending.get());
        self.removed.swap(false, Ordering::Relaxed) || pending
    }
}
