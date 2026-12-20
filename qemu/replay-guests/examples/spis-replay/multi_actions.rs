use super::*;
use hid_reports::Key;

use super::traffic::{self, Script};

macro_rules! marker {
    ($name:ident, $value:literal) => {
        #[inline(never)]
        #[unsafe(no_mangle)]
        fn $name() {
            black_box($value);
        }
    };
}

marker!(mixed_begin, 101);
marker!(mixed_one, 102);
marker!(mixed_two, 103);
marker!(mixed_inject, 104);
marker!(mixed_tick, 105);
marker!(mixed_finish, 106);

struct Half<'a> {
    data: [u8; MAX_TRANSFER],
    ready: &'a Cell<bool>,
    phase: usize,
    second: bool,
    transfers: &'a Cell<usize>,
}

impl Socket for Half<'_> {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        let n = self.transfers.get();
        if n != 0 {
            if self.second {
                mixed_two();
            } else {
                mixed_one();
            }
        }
        self.transfers.set(n + 1);
        match n {
            0 => {
                assert_eq!(tx, [2, 0x80]);
                poll_fn(|_| {
                    if self.ready.get() {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                })
                .await;
                rx[..34].copy_from_slice(&self.data[..34]);
                Some(34)
            }
            1 => {
                assert_eq!(tx, [2, 0x80]);
                poll_fn(|cx| {
                    if self.phase == 0 {
                        return Poll::Ready(());
                    }
                    self.phase -= 1;
                    if self.second && self.phase == 0 {
                        mixed_inject();
                        cx.waker().wake_by_ref();
                    }
                    Poll::Pending
                })
                .await;
                rx[..2].fill(0xff);
                Some(2)
            }
            2 => {
                assert!(matches!(tx, [2, 0x82 | 0x85]));
                core::future::pending().await
            }
            _ => unreachable!(),
        }
    }
}

fn expected(shift: u8, keys: u8) -> [u8; 30] {
    let mut expected = [0; 30];
    expected[0] = 1;
    expected[1] = shift;
    expected[2 + Key::P as usize / 8] = keys;
    expected
}

#[inline(never)]
fn scenario(swapped: bool, release_first: bool, phase: usize, setup: Script) {
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    let ids = if swapped { [2, 1] } else { [1, 2] };
    frames::connect_as(&bridge, ids);
    let traffic = Traffic::default();
    let mut usb = Usb::new([0; 2], &events, &traffic::Power);
    let mut transport = pin!(usb.run(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut cx = Context::from_waker(Waker::noop());
    {
        let mut poll = || assert!(transport.as_mut().poll(&mut cx).is_pending());
        for _ in 0..6 {
            poll();
        }
        assert_eq!(traffic.reports.take(), 4);
        traffic::load(setup);
        for _ in 0..40 * setup.requests() {
            traffic::pump(&traffic.input, &traffic.replies, &traffic.event);
            poll();
            if traffic::finished(traffic.replies.get()) {
                break;
            }
        }
        assert!(traffic::finished(traffic.replies.get()));
        assert_eq!(traffic.replies.take(), setup.replies());
        assert!(traffic.input.get().is_empty());
        let left = if swapped { Port::Two } else { Port::One };
        for keys in [4, if release_first { 5 } else { 6 }] {
            bridge.transfer(left, 0, &[2, 1]).unwrap();
            bridge
                .transfer(left, 0, &frame(1, HAS_KEYS, &[keys, 0, 0, 0, 0], 1)[..34])
                .unwrap();
            bridge.transfer(left, 0, &[0xff; 2]).unwrap();
        }
        poll();
        assert_eq!(traffic.reports.take(), 1);
        assert_eq!(traffic.keyboard.get(), expected(2, 0));
    }
    for port in [Port::One, Port::Two] {
        bridge.transfer(port, 0, &[2, 1]).unwrap();
    }
    let ready = Cell::new(false);
    let transfers = [Cell::new(0), Cell::new(0)];
    let half = |index: usize| {
        let id = ids[index];
        let keys = if id == 2 {
            1
        } else if release_first {
            6
        } else {
            5
        };
        Half {
            data: frame(id, HAS_KEYS, &[keys, 0, 0, 0, 0], 1),
            ready: &ready,
            phase,
            second: index == 1,
            transfers: &transfers[index],
        }
    };
    let mut runtime = pin!(join(bridge.run(half(0), half(1), || 0), transport));
    let mut poll = || assert!(runtime.as_mut().poll(&mut cx).is_pending());
    poll();
    ready.set(true);
    let mut reports = [(0, [0; 30]); 4];
    mixed_begin();
    for (turn, report) in reports.iter_mut().enumerate() {
        if turn >= 2 {
            mixed_tick();
            bridge.tick(turn as u32 - 1, [true; 2]);
        }
        poll();
        *report = (traffic.reports.take(), traffic.keyboard.get());
    }
    mixed_finish();
    const P: u8 = 1 << (Key::P as usize % 8);
    const Q: u8 = 1 << (Key::Q as usize % 8);
    const R: u8 = 1 << (Key::R as usize % 8);
    let sequence = if release_first {
        [
            (1, expected(0, 0)),
            (1, expected(0, P)),
            (1, expected(0, P | Q | R)),
            (0, expected(0, P | Q | R)),
        ]
    } else {
        [
            (1, expected(2, R)),
            (1, expected(2, R | Q)),
            (0, expected(2, R | Q)),
            (1, expected(0, Q | R)),
        ]
    };
    assert_eq!(reports, sequence);
    assert_eq!(transfers.each_ref().map(Cell::get), [3, 3]);
}

pub(crate) fn run() {
    let setup = |first: u16, second: u16| {
        let mut keys = [0; 16];
        keys[..3].copy_from_slice(&[first, second, 53980]);
        keys[15] = 20;
        Script::default()
            .words(
                config_protocol::Table::MultiActions,
                &[19, 21, 22, 23, 24, 1],
            )
            .keymap(&keys, 0)
            .default_layer()
    };
    let scripts = [setup(21, 225), setup(225, 21)];
    for swapped in [false, true] {
        for release_first in [false, true] {
            let rebuild_polls = if release_first {
                dygma_protocol::ROWS
            } else {
                0
            };
            for phase in 1..=5 + rebuild_polls {
                scenario(
                    swapped,
                    release_first,
                    phase,
                    scripts[usize::from(release_first)],
                );
            }
        }
    }
}
