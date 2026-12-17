#![no_std]
#![no_main]

#[path = "spis-replay/contention.rs"]
mod contention;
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
use defy_core::wired::Port;
use defy_protocol::{HAS_KEYS, Packet, SLOT_SIZE, spi::MAX_TRANSFER};
use embassy_nrf as _;
use neuron_wireless::{
    Events,
    wired::{Bridge, Socket},
};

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

fn frame(device: u8, command: u8, payload: &[u8], count: usize) -> [u8; MAX_TRANSFER] {
    let mut data = [0; MAX_TRANSFER];
    data[..2].copy_from_slice(&[(2 + count * SLOT_SIZE) as u8, 3]);
    for i in 0..count {
        let packet = Packet {
            command,
            device,
            more: i + 1 < count,
            payload: if command == HAS_KEYS && i % 2 == 1 {
                &[0; 5]
            } else {
                payload
            },
        };
        let offset = 2 + i * SLOT_SIZE;
        data[offset..offset + SLOT_SIZE].copy_from_slice(&packet.to_spi_slot().unwrap());
    }
    data
}

fn replay(command: u8, payload: &[u8], count: usize) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    connect(&bridge);
    measure(&bridge, command, payload, count);
}

fn connect(bridge: &Bridge) {
    bridge.tick(0, [true; 2]);
    for (port, id) in [(Port::One, 1), (Port::Two, 2)] {
        for cmd in [1, 2] {
            bridge.transfer(port, 0, &[2, 1]).unwrap();
            bridge
                .transfer(port, 0, &frame(id, cmd, &[], 1)[..34])
                .unwrap();
            bridge.transfer(port, 0, &[2, 2]).unwrap();
            bridge.transfer(port, 0, &[0xff; 34]).unwrap();
        }
        assert!(bridge.connected(port).is_some());
    }
    for port in [Port::One, Port::Two] {
        for _ in 0..2 {
            bridge.transfer(port, 0, &[2, 2]).unwrap();
            bridge.transfer(port, 0, &[0xff; 34]).unwrap();
        }
    }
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
