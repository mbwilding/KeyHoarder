#![no_std]
#![no_main]

#[path = "spis-replay/contention.rs"]
mod contention;
#[path = "spis-replay/frames.rs"]
mod frames;
use frames::{connect, frame};
#[path = "spis-replay/power.rs"]
mod power;
use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    hint::black_box,
    panic::PanicInfo,
    pin::pin,
    task::{Context, Poll, Waker},
};
use dygma_neuron_wireless::{
    Events,
    bridge::{Bridge, Socket},
};
use dygma_protocol::{HAS_KEYS, SLOT_SIZE, spi::MAX_TRANSFER};
use dygma_split_link::wired::Port;
use embassy_nrf as _;

#[inline(never)]
fn begin() {
    black_box(1);
}
#[inline(never)]
fn armed() {
    black_box(2);
}
#[inline(never)]
fn finish() {
    black_box(3);
}
#[inline(never)]
fn idle() {
    black_box(5);
}

#[inline(never)]
fn success() {
    black_box(4);
}

struct Mock {
    next: Cell<Option<usize>>,
    data: RefCell<[u8; MAX_TRANSFER]>,
}

impl Mock {
    fn new() -> Self {
        Self {
            next: Cell::new(None),
            data: RefCell::new([0; MAX_TRANSFER]),
        }
    }
    fn send(&self, frame: &[u8]) {
        let mut data = [0; MAX_TRANSFER];
        data[..frame.len()].copy_from_slice(frame);
        self.data.replace(data);
        self.next.set(Some(frame.len()));
    }
}

impl Socket for &Mock {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        black_box(tx);
        armed();
        poll_fn(|_| match self.next.take() {
            None => {
                idle();
                Poll::Pending
            }
            Some(n) => {
                rx[..n].copy_from_slice(&self.data.borrow()[..n]);
                Poll::Ready(Some(n))
            }
        })
        .await
    }
}

fn replay(command: u8, payload: &[u8], count: usize) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    connect(&bridge);
    measure(&bridge, command, payload, count);
}

fn measure(bridge: &Bridge, command: u8, payload: &[u8], count: usize) {
    let one = Mock::new();
    let two = Mock::new();
    let mut sockets = pin!(bridge.run(&one, &two, || 1));
    let mut poll = || {
        assert!(
            sockets
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        )
    };
    poll();
    if count == 0 {
        one.send(&[0xff; 2]);
        two.send(&[0xff; 2]);
    } else {
        one.send(&[2, 1]);
        two.send(&[2, 1]);
        poll();
        let len = 2 + count * SLOT_SIZE;
        one.send(&frame(1, command, payload, count)[..len]);
        two.send(&frame(2, command, payload, count)[..len]);
    }
    begin();
    poll();
    finish();
    assert!(one.next.get().is_none() && two.next.get().is_none());
}

#[cortex_m_rt::entry]
fn main() -> ! {
    if option_env!("DEFY_MIXED_MULTI_ACTIONS").is_some() {
        contention::multi_actions::run();
        success();
        cortex_m::peripheral::SCB::sys_reset()
    }
    replay(0, &[], 0);
    replay(HAS_KEYS, &[1, 0, 0, 0, 0], 1);
    replay(HAS_KEYS, &[1, 0, 0, 0, 0], 4);
    replay(42, &[0xaa; 28], 4);
    replay(HAS_KEYS, &[0xff; 5], 4);
    contention::run();
    power::run();
    success();
    cortex_m::peripheral::SCB::sys_reset()
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}
