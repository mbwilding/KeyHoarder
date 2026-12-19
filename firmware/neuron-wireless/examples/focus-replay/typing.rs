mod bindings;
use super::*;
use bindings::Bindings;
use core::cell::Cell;
use dygma_protocol::HAS_KEYS;

pub(super) struct Half<'a> {
    pub(super) ready: &'static AtomicBool,
    pub(super) frame: &'a Cell<&'a [u8]>,
}

impl Socket for Half<'_> {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        black_box(tx);
        if option_env!("DEFY_VOLUME_STAGGER").is_some() && core::ptr::eq(self.ready, &TWO) {
            armed_two();
        } else {
            armed();
        }
        poll_fn(|_| {
            if !self.ready.swap(false, Ordering::Relaxed) {
                return Poll::Pending;
            }
            let frame = self.frame.get();
            rx[..frame.len()].copy_from_slice(frame);
            Poll::Ready(Some(frame.len()))
        })
        .await
    }
}

pub(super) const MAP_LEN: usize = b"keymap.custom".len() + 6 * 2 + 74 * 3 + 720 * 2 + 1;
const DENSE_TURNS: usize = 170 + 85 + 148 + 74;
const TAPS: usize = DENSE_TURNS.div_ceil(4);

pub(super) const fn mapping() -> [u8; MAP_LEN] {
    let mut buf = line(b"keymap.custom", b" 0");
    let mut pos = b"keymap.custom".len();
    let mut key = 4;
    while key < 84 {
        buf[pos] = b' ';
        pos += 1;
        if key >= 10 {
            buf[pos] = b'0' + key / 10;
            pos += 1;
        }
        buf[pos] = b'0' + key % 10;
        pos += 1;
        key += 1;
    }
    buf
}

#[derive(Clone, Copy, PartialEq)]
enum Arrival {
    Entry,
    Late,
    Deferred,
    Serviced,
}

pub(super) fn run() {
    for dense in [false, true] {
        for playback in [false, true] {
            for tick_on_data in [false, true] {
                scenario(dense, playback, tick_on_data, Arrival::Entry, None, 0);
            }
        }
    }
    for arrival in [Arrival::Late, Arrival::Deferred, Arrival::Serviced] {
        for tick_on_data in [false, true] {
            scenario(true, true, tick_on_data, arrival, None, 0);
        }
    }
    for (superkey, combo, mode) in [
        (false, false, Arrival::Entry),
        (true, false, Arrival::Entry),
        (false, true, Arrival::Entry),
        (true, true, Arrival::Entry),
        (true, true, Arrival::Late),
    ] {
        for tick_on_data in [false, true] {
            scenario(
                false,
                false,
                tick_on_data,
                mode,
                Some(Bindings { superkey, combo }),
                0,
            );
        }
    }
}

pub(super) fn superkey_phases() {
    for tick_on_data in [false, true] {
        for delay in 0..4 {
            scenario(true, true, tick_on_data, Arrival::Late, None, delay);
        }
    }
}

#[inline(never)]
fn tap_press() {
    black_box(32);
}
#[inline(never)]
fn tap_release() {
    black_box(33);
}
#[inline(never)]
fn hid_sent() {
    black_box(34);
}

fn complete_pair() {
    inject();
    interrupt::TWISPI1.pend();
    interrupt::GPIOTE.pend();
}

#[inline(never)]
fn scenario(
    dense: bool,
    playback: bool,
    tick_on_data: bool,
    mode: Arrival,
    bindings: Option<Bindings>,
    delay: usize,
) {
    let late = mode == Arrival::Late;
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
    let matrices = [1, 2].map(|id| {
        let rows = if bindings.is_some() {
            let (single, chord) = if id == 1 { (1, 3) } else { (0, 1) };
            [[0; 5], [single, 0, 0, 0, 0], [chord, 0, 0, 0, 0]]
        } else {
            [[0; 5], [0x0f; 5], [0xff; 5]]
        };
        rows.map(|row| frames::frame(id, HAS_KEYS, &row, 1))
    });
    let left = Cell::new(&[2, 1][..]);
    let right = Cell::new(&[2, 1][..]);
    let now = Cell::new(0u32);
    let arrival = Cell::new(None);
    let housekeeping = |_: &mut Context<'_>, service: &mut dyn FnMut()| {
        let Some(tick) = arrival.take() else {
            return;
        };
        let mid = tick && now.get() > 0 && matches!(mode, Arrival::Deferred | Arrival::Serviced);
        if !late && !mid {
            complete_pair();
        }
        if !tick {
            return;
        }
        now.set(now.get() + 1);
        if mid {
            let step = now.get() - 2;
            let checkpoints: u32 = if (step / 2).is_multiple_of(2) { 5 } else { 10 };
            let target = [1, checkpoints.div_ceil(2), checkpoints - 1][(step % 3) as usize];
            let mut point = 0;
            bridge.tick_with_service(now.get(), [true; 2], &mut || {
                point += 1;
                if mode == Arrival::Serviced {
                    service();
                }
                if point == target {
                    scan_inject();
                    interrupt::TWISPI1.pend();
                    interrupt::GPIOTE.pend();
                }
            });
            assert_eq!(point, checkpoints);
        } else {
            bridge.tick_with_service(now.get(), [true; 2], service);
        }
        if !late {
            housekeeping_done();
        }
    };
    let mut sockets = pin!(bridge.run_with_housekeeping(
        Half {
            ready: &ONE,
            frame: &left
        },
        Half {
            ready: &TWO,
            frame: &right
        },
        || now.get(),
        housekeeping
    ));
    let mut cx = Context::from_waker(Waker::noop());
    let mut poll = || {
        let measured = arrival.get().is_some();
        if late {
            if measured {
                complete_pair();
            }
        } else {
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
        }
        if measured {
            usb_poll();
        }
        assert!(transport.as_mut().poll(&mut cx).is_pending());
        if late {
            assert!(sockets.as_mut().poll(&mut cx).is_pending());
        }
    };
    for _ in 0..6 {
        poll();
    }
    assert!(traffic.initial_layer.get());
    static KEYS: [u8; MAP_LEN] = mapping();
    static MACRO: [u8; 11 + TAPS * 6] = line(b"macros.map", b" 8 100");
    let mut setup = |input: &'static [u8]| {
        traffic.input.set(input);
        traffic.replies.set(0);
        for _ in 0..128 {
            poll();
            if traffic.replies.get() == 1 {
                return;
            }
        }
        panic!();
    };
    if let Some(keys) = bindings {
        keys.configure(&mut setup);
    } else {
        setup(&KEYS);
        setup(b"keymap.onlyCustom 1\n");
    }
    if playback {
        setup(&MACRO);
        setup(b"macros.trigger 0\n");
    }
    let mut observed = bindings.map(|keys| keys.observe(&traffic, tick_on_data != late));
    let mut turn = 0;
    let mut request = |input: &'static [u8], expected: usize, skip: usize| {
        if !SUPERKEY_PHASES {
            traffic.input.set(input);
        }
        traffic.output_len.set(0);
        traffic.replies.set(0);
        begin();
        for step in 0..300 {
            if SUPERKEY_PHASES && step == skip {
                traffic.input.set(input);
            }
            let edges = traffic.tap_edges.get();
            let reports = traffic.reports.get();
            let data = turn % 2 == 1;
            let mask = if bindings.is_some() {
                bindings::matrix(turn / 2)
            } else if dense {
                1 + (turn / 4) % 2
            } else {
                0
            };
            for (frame, options) in [(&left, &matrices[0]), (&right, &matrices[1])] {
                frame.set(if data { &options[mask][..34] } else { &[2, 1] });
            }
            let before = traffic.replies.get();
            arrival.set(Some(data == tick_on_data));
            poll();
            assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
            if SUPERKEY_PHASES {
                if traffic.tap_edges.get() != edges {
                    assert_eq!(traffic.tap_edges.get(), edges + 1);
                    if edges % 2 == 0 {
                        tap_press();
                    } else {
                        tap_release();
                    }
                }
                if traffic.reports.get() != reports {
                    assert_eq!(traffic.reports.get(), reports + 1);
                    hid_sent();
                }
            }
            if let Some(check) = &mut observed {
                check(turn);
            }
            turn += 1;
            if traffic.replies.get() != before {
                packet();
                assert_eq!(traffic.replies.get(), before + 1);
            }
            if traffic.replies.get() == expected / 64 + 1 {
                assert_eq!(traffic.output_len.get(), expected);
                assert!(traffic.input.get().is_empty());
                finish();
                return;
            }
        }
        panic!();
    };
    static COLOURS: [u8; 13 + 1780 * 3] = line(b"colormap.map", b" 15");
    static SUPER: [u8; 14 + 774 * 6] = line(b"superkeys.map", b" 65534");
    request(&COLOURS, 5, 0);
    request(b"colormap.map\n", 1780 * 3 + 5, 0);
    if let Some(keys) = bindings {
        static MACROS: [u8; 11 + 2048 * 4] = line(b"macros.map", b" 255");
        request(&MACROS, 5, 0);
        request(b"macros.map\n", 2048 * 4 + 5, 0);
        let mut check = observed.unwrap();
        for _ in 0..4 {
            poll();
            check(turn);
        }
        assert_eq!(turn, bindings::TURNS);
        assert_eq!(now.get() as usize, turn / 2);
        assert_eq!(
            traffic.reports.get(),
            4 + bindings::CYCLES * keys.reports_per_cycle()
        );
        assert_eq!(traffic.tap_edges.get(), bindings::CYCLES * 2);
        assert!(!traffic.keys_down.get());
        return;
    }
    request(&SUPER, 5, delay);
    request(b"superkeys.map\n", 774 * 6 + 5, 0);
    for _ in 0..4 {
        poll();
    }
    if SUPERKEY_PHASES {
        assert!(matches!(turn - delay, 475 | DENSE_TURNS));
    } else {
        assert_eq!(turn, DENSE_TURNS);
    }
    assert_eq!(now.get() as usize, (turn + usize::from(!tick_on_data)) / 2);
    let edges = if playback { now.get() as usize } else { 0 };
    assert_eq!(traffic.tap_edges.get(), edges);
    assert_eq!(
        traffic.reports.get(),
        4 + edges + if dense { 2 * ((turn + 2) / 4) } else { 0 }
    );
    let end = (TAPS * 2) as u32;
    for time in now.get() + 1..=end {
        bridge.tick(time, [true; 2]);
        poll();
    }
    for (port, frames) in [
        dygma_split_link::wired::Port::One,
        dygma_split_link::wired::Port::Two,
    ]
    .into_iter()
    .zip(&matrices)
    {
        if turn.is_multiple_of(2) {
            bridge.transfer(port, end, &[2, 1]).unwrap();
        }
        bridge.transfer(port, end, &frames[0][..34]).unwrap();
    }
    for _ in 0..4 {
        poll();
    }
    assert_eq!(traffic.tap_edges.get(), if playback { TAPS * 2 } else { 0 });
    assert!(!traffic.keys_down.get());
}
