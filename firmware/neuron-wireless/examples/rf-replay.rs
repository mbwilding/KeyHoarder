#![no_std]
#![no_main]

#[path = "common/semihost.rs"]
mod semihost;
#[path = "spis-replay/traffic.rs"]
mod traffic;
#[path = "spis-replay/usb.rs"]
mod usb;
use core::{
    pin::pin,
    task::{Context, Waker},
};
use defy_protocol::{
    HAS_KEYS, MAX_RF_SIZE, Packet, Side,
    rf::{QUEUE_CAPACITY, Receive, Transmit, side_device},
};
use embassy_nrf as _;
use neuron_wireless::{Events, Usb, connection::rf::Pair, wired::Bridge};
use semihost::print;
use traffic::{Power, line};
use usb::{DriverMock, Traffic};

#[cfg(feature = "settings-replay")]
use core::cell::{Cell, RefCell};
#[cfg(feature = "settings-replay")]
use defy_core::focus::{
    Focus,
    image::{
        journal::{Controller, Journal, Progress, Runtime},
        writer::{Completion, Input},
    },
};

const SIDES: [Side; 2] = [Side::Left, Side::Right];
static INPUT: [u8; 10 + 4 * 2048 + 1] = line(b"macros.map", b" 255");

fn input(pair: &mut Pair, side: Side, command: u8, payload: &[u8]) -> Receive {
    let mut buf = [0; MAX_RF_SIZE];
    let frame = Packet {
        device: side_device(side),
        command,
        more: false,
        payload,
    }
    .write_rf(&mut buf)
    .unwrap();
    let (rx, tx) = pair
        .pipe(side)
        .gateway([frame, &[]], 127, 0, |_| panic!())
        .unwrap();
    assert_eq!(tx, Transmit::Idle);
    rx
}

fn connect(pair: &mut Pair, events: &Events) {
    assert_eq!(pair.notify_host(Default::default(), true), [Ok(false); 2]);
    for side in SIDES {
        pair.pipe(side).set_online(true);
    }
    for now in 0..6 {
        for side in SIDES {
            let pipe = pair.pipe(side);
            let (_, tx) = pipe
                .gateway([&[], &[]], 127, MAX_RF_SIZE, |bytes| {
                    Packet::from_rf(bytes).unwrap().0.command
                })
                .unwrap();
            if matches!(now, 2 | 5) {
                assert_eq!(tx, Transmit::Submitted(1));
            } else {
                assert_eq!(tx, Transmit::Idle);
            }
            if now == 5 {
                assert_eq!(input(pair, side, 2, &[]), Receive::Accepted(6));
            }
        }
        assert_eq!(pair.poll_usb(events, now), [Ok((now == 5).then_some(2)); 2]);
    }
    for side in SIDES {
        for _ in 0..10 {
            if pair
                .pipe(side)
                .gateway([&[], &[]], 127, MAX_RF_SIZE, |_| ())
                .unwrap()
                .1
                == Transmit::Idle
            {
                break;
            }
        }
    }
}

#[inline(never)]
fn replay(
    blocked: Side,
    extra: usize,
    #[cfg(feature = "settings-replay")] (focus, controller): (&mut Focus, Controller<'_>),
) {
    let events = Events::new();
    events.set_configured(true);
    let traffic = Traffic {
        verify_cdc: Some(|offset, bytes| {
            for (pos, &byte) in (offset..).zip(bytes) {
                let expected = match pos {
                    0..5 => b"\r\n.\r\n"[pos],
                    5..8197 => b"255 "[(pos - 5) % 4],
                    _ => b"\r\n.\r\n"[pos - 8197],
                };
                assert_eq!(byte, expected);
            }
        }),
        ..Default::default()
    };
    let mut usb = Usb::new([0; 2], &events, &Power);
    let driver = DriverMock {
        traffic: &traffic,
        next_in: 0,
    };
    #[cfg(feature = "settings-replay")]
    let clock = Cell::new(0u32);
    #[cfg(feature = "settings-replay")]
    let polled = Cell::new(false);
    #[cfg(feature = "settings-replay")]
    let tickets = Cell::new(0);
    #[cfg(feature = "settings-replay")]
    let controller = RefCell::new(controller);
    #[cfg(feature = "settings-replay")]
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        let mut save = controller.borrow_mut();
        let now = clock.get();
        if polled.replace(true) {
            save.observe(input, now);
            return;
        }
        match save.poll_deferred(input, now) {
            Progress::Idle | Progress::Wait(_) => return,
            Progress::More => (),
            Progress::Submitted(ticket) => {
                assert_eq!(ticket, tickets.get() + 1);
                tickets.set(ticket);
                assert!(save.complete(now, ticket, Completion::Success));
            }
            p => panic!("journal {p:?}"),
        }
        cx.waker().wake_by_ref();
    });
    #[cfg(feature = "settings-replay")]
    usb.set_replay_focus(&mut session);
    #[cfg(feature = "settings-replay")]
    let mut transport = pin!(usb.run_replay(driver));
    #[cfg(not(feature = "settings-replay"))]
    let mut transport = pin!(usb.run(driver));
    let mut cx = Context::from_waker(Waker::noop());
    let mut poll = || {
        #[cfg(feature = "settings-replay")]
        {
            clock.set(clock.get() + 1);
            polled.set(false);
        }
        assert!(transport.as_mut().poll(&mut cx).is_pending());
    };
    for _ in 0..6 {
        poll();
    }
    let mut pair = Pair::default();
    connect(&mut pair, &events);
    let bridge = Bridge::new(&events);
    bridge.tick(0, [false; 2]);
    for (side, rows) in SIDES.into_iter().zip([[0, 0, 0, 0, 1], [0, 4, 0, 0, 0]]) {
        assert_eq!(
            input(&mut pair, side, HAS_KEYS, &rows),
            Receive::Accepted(11)
        );
    }
    assert_eq!(pair.poll_usb(&events, 6), [Ok(Some(HAS_KEYS)); 2]);
    for _ in 0..4 {
        poll();
    }
    assert!(traffic.keys_down.get());
    let baseline = traffic.keyboard_reports.get();
    for _ in 0..QUEUE_CAPACITY {
        assert_eq!(input(&mut pair, blocked, 40, &[75]), Receive::Accepted(7));
    }
    traffic.blocked.set(true);
    traffic.input.set(&INPUT);
    let mut queued = [false; 2];
    let mut releases = [0; 2];
    for turn in 1..=QUEUE_CAPACITY + 1 {
        for (i, side) in SIDES.into_iter().enumerate() {
            if !queued[i] {
                queued[i] = match input(&mut pair, side, HAS_KEYS, &[0; 5]) {
                    Receive::Blocked => false,
                    Receive::Accepted(11) => true,
                    _ => panic!(),
                };
            }
        }
        for (i, callback) in pair
            .poll_usb(&events, turn as u64 * 1000)
            .into_iter()
            .enumerate()
        {
            if callback.unwrap() == Some(HAS_KEYS) {
                releases[i] = turn;
            }
        }
        pair.drain_telemetry(&events, extra);
        bridge.tick(turn as u32, [false; 2]);
        poll();
    }
    assert_eq!(
        releases,
        SIDES.map(|s| if s == blocked {
            QUEUE_CAPACITY.div_ceil(extra + 1) + 1
        } else {
            1
        })
    );
    assert_eq!(traffic.keyboard_reports.get(), baseline);
    assert!(traffic.blocked_polls.get() > 0);
    for _ in 0..512 {
        poll();
        if traffic.replies.get() != 0 {
            break;
        }
    }
    assert_eq!(traffic.output_len.get(), 5);
    #[cfg(feature = "settings-replay")]
    clock.set(clock.get() + 5000);
    traffic.input.set(b"macros.map\n");
    for _ in 0..512 {
        poll();
        if traffic.output_len.get() >= 8202 {
            break;
        }
    }
    assert_eq!(traffic.output_len.get(), 8202);
    assert_eq!(traffic.keyboard_reports.get(), baseline);
    traffic.blocked.set(false);
    for _ in 0..128 {
        poll();
    }
    #[cfg(feature = "settings-replay")]
    {
        for t in 0..512 {
            for side in SIDES {
                assert_eq!(input(&mut pair, side, 40, &[75]), Receive::Accepted(7));
            }
            assert_eq!(
                pair.poll_usb(&events, 6_000_000 + t * 1000),
                [Ok(Some(40)); 2]
            );
            poll();
            if tickets.get() == 68 && !controller.borrow().journal().recovering() {
                break;
            }
        }
        assert_eq!(tickets.get(), 68);
        assert!(!controller.borrow().journal().recovering());
    }
    assert!(traffic.input.get().is_empty());

    assert_eq!(traffic.keyboard_reports.get(), baseline + 2);
    assert!(!traffic.keys_down.get());
    let mut report = [0u8; 30];
    report[0] = 1;
    assert_eq!(traffic.keyboard.get(), report);
    if blocked == Side::Left {
        report[1] = 1;
    } else {
        report[4] = 8;
    }
    assert_eq!(traffic.previous.get(), report);
    print(format_args!(
        "replay {blocked:?} extra {extra} releases {releases:?} replies {}",
        traffic.replies.get()
    ));
}

#[cortex_m_rt::entry]
fn main() -> ! {
    print(format_args!(
        "bytes pair {} events {} usb {} bridge {}",
        size_of::<Pair>(),
        size_of::<Events>(),
        size_of::<Usb>(),
        size_of::<Bridge>()
    ));
    #[cfg(feature = "settings-replay")]
    let runtime = cortex_m::singleton!(: Runtime = Runtime::default()).unwrap();
    for side in SIDES {
        for extra in [0, 3, 7, 15] {
            #[cfg(not(feature = "settings-replay"))]
            replay(side, extra);
            #[cfg(feature = "settings-replay")]
            {
                *runtime = Runtime::default();
                let mut journal = Journal::factory();
                replay(side, extra, runtime.open(&mut journal).unwrap());
                assert_eq!(&journal.selected()[4474..4474 + 2048], &[255; 2048]);
            }
        }
    }
    success();
    cortex_m::peripheral::SCB::sys_reset()
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    print(format_args!("failed {info}"));
    cortex_m::peripheral::SCB::sys_reset()
}

#[inline(never)]
fn success() {
    print(format_args!("replay passed"));
}
