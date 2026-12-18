use super::*;
use image::{
    journal::{Journal, Progress, Runtime},
    writer::Input,
};

pub(super) fn run() {
    let runtime = cortex_m::singleton!(: Runtime = Runtime::default()).unwrap();
    let mut journal = Journal::factory();
    transfer(runtime.open(&mut journal).unwrap(), false);
    assert!(journal.recovering());
    assert_eq!(journal.selected()[1896], 42);
    *runtime = Runtime::default();
    transfer(runtime.open(&mut journal).unwrap(), true);
    assert!(!journal.recovering());
    assert_eq!(journal.selected()[1896], 42);
}

#[inline(never)]
fn transfer((focus, mut controller): (&mut Focus, image::journal::Controller<'_>), recovery: bool) {
    if !recovery {
        edit(focus, b"led.brightness 42\n");
    }
    controller.request_reset();
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let mut sockets = pin!(bridge.run(Completion(&ONE), Completion(&TWO), || 1));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    let batch = option_env!("DEFY_SETTINGS_WORDS").map(|value| value.parse::<usize>().unwrap());
    if let Some(words) = batch {
        assert!((1..=64).contains(&words));
    }
    let arrive = || {
        inject();
        interrupt::TWISPI1.pend();
        interrupt::GPIOTE.pend();
    };
    let mut service = || {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
    };
    let mut group = |count: usize| {
        begin();
        for _ in 0..count {
            arrive();
            let mut input = Input::Live(focus);
            let Some(words) = batch else {
                let step = controller.poll(&mut input, 0);
                service();
                assert_eq!(step, Progress::More);
                continue;
            };
            let step = if option_env!("DEFY_SETTINGS_MARKERS").is_some() {
                controller.poll_transaction(&mut input, 0)
            } else {
                controller.poll_request(&mut input, 0)
            };
            service();
            if let Progress::Submitted(ticket) = step {
                let mut pending = controller.pending(ticket).unwrap();
                let stride = match pending.operation() {
                    image::journal::Operation::Erase
                    | image::journal::Operation::Publish
                    | image::journal::Operation::Retire => 1,
                    image::journal::Operation::Program { .. } => words,
                };
                for first in (0..pending.units()).step_by(stride) {
                    arrive();
                    assert!(pending.apply(first..(first + stride).min(pending.units())));
                    service();
                }
                arrive();
                assert!(controller.complete(0, ticket, image::writer::Completion::Success));
                service();
            } else {
                assert_eq!(step, Progress::More);
            }
        }
        finish();
        (controller.staging(), controller.journal().recovering())
    };
    if recovery {
        assert_eq!(group(1), (false, true));
        assert_eq!(group(130), (false, false));
        assert_eq!(
            controller.poll(&mut Input::Live(focus), 0),
            Progress::ResetReady
        );
    } else {
        assert_eq!(group(72), (false, false));
        assert_eq!(group(1), (true, false));
        assert_eq!(group(129), (false, false));
        assert_eq!(group(14), (false, true));
        assert_eq!(group(1), (false, true));
        assert_eq!(group(64), (false, true));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Arrival {
    Combined,
    Usb,
    Storage,
}

#[inline(never)]
pub(crate) fn wired(
    focus: &mut Focus,
    controller: image::journal::Controller<'_>,
    arrival: Arrival,
) {
    use core::cell::Cell;
    let storage = crate::storage::Storage::<true>::new(controller, 0);
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        storage.service(input, cx)
    });
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let traffic = Traffic::default();
    let mut usb = Usb::new([0; 2], &events, &Power);
    usb.set_replay_focus(&mut session);
    let mut transport = pin!(usb.run_replay(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let matrices = [1, 2].map(|id| {
        [0, 0x0f, 0xff].map(|bits| frames::frame(id, defy_protocol::HAS_KEYS, &[bits; 5], 1))
    });
    let left = Cell::new(&[2, 1][..]);
    let right = Cell::new(&[2, 1][..]);
    let clock = Cell::new(0);
    let mut sockets = pin!(bridge.run(
        typing::Half {
            ready: &ONE,
            frame: &left
        },
        typing::Half {
            ready: &TWO,
            frame: &right
        },
        || clock.get(),
    ));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    let stall = option_env!("DEFY_SETTINGS_UNBLOCKED").is_none();
    let mut poll = || {
        let before = traffic.keyboard_reports.get();
        assert!(
            transport
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        if option_env!("DEFY_SETTINGS_AUDIT").is_some() && traffic.keyboard_reports.get() != before
        {
            assert_eq!(traffic.keyboard_reports.get(), before + 1);
            crate::memory::print(format_args!("keyboard {:?}", traffic.keyboard.get()));
        }
    };
    for _ in 0..6 {
        storage.begin_turn(false);
        poll();
    }
    assert!(traffic.initial_layer.get());
    traffic.input.set(b"led.brightness 42\n");
    for _ in 0..4 {
        storage.begin_turn(false);
        poll();
    }
    assert_eq!(traffic.output_len.get(), 5);
    traffic.input.set(b"macros.map\n");
    let arrive = || {
        inject();
        interrupt::TWISPI1.pend();
        interrupt::GPIOTE.pend();
    };
    let mut service = || {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
    };
    let mut turns = 0;
    begin();
    for turn in 0..1024 {
        storage.clock.set(1001 + turn);
        let index = (turn / 4 % 3) as usize;
        for (frame, rows) in [(&left, &matrices[0]), (&right, &matrices[1])] {
            frame.set(if turn % 2 == 1 {
                &rows[index][..34]
            } else {
                &[2, 1]
            });
        }
        clock.set(turn);
        bridge.tick(turn, [true; 2]);
        traffic.blocked.set(stall && (10..58).contains(&turn));
        let deferred = storage.begin_turn(arrival != Arrival::Combined);
        if !deferred || arrival != Arrival::Storage {
            arrive();
        }
        poll();
        if deferred {
            service();
            if arrival == Arrival::Storage {
                arrive();
            }
            storage.advance(&mut storage.controller.borrow_mut());
        }
        service();
        turns += 1;
        if storage.idle.get() && storage.tickets.get() == 70 {
            break;
        }
    }
    finish();
    assert!(storage.idle.get());
    assert_eq!(storage.boundary.get(), 142);
    assert_eq!(traffic.output_len.get(), 4106);
    assert_eq!(turns, 490);
    if stall {
        assert_eq!(traffic.keyboard_reports.get(), 370);
    }
    assert_eq!(traffic.blocked_polls.get(), if stall { 48 } else { 0 });
    for data in [false, true] {
        for (frame, rows) in [(&left, &matrices[0]), (&right, &matrices[1])] {
            frame.set(if data { &rows[0][..34] } else { &[2, 1] });
        }
        clock.set(clock.get() + 1);
        bridge.tick(clock.get(), [true; 2]);
        ONE.store(true, Ordering::Relaxed);
        TWO.store(true, Ordering::Relaxed);
        service();
    }
    let mut last = 0;
    for i in 1..=128 {
        bridge.tick(clock.get() + i, [true; 2]);
        let before = traffic.keyboard_reports.get();
        storage.begin_turn(false);
        poll();
        if traffic.keyboard_reports.get() != before {
            last = i;
        }
    }
    crate::memory::print(format_args!(
        "drain={last} reports={} total={} held={}",
        traffic.keyboard_reports.get(),
        traffic.reports.get(),
        traffic.keys_down.get()
    ));
    assert_eq!(traffic.keyboard_reports.get(), 452);
    assert_eq!(last, if stall { 97 } else { 49 });
    assert!(!traffic.keys_down.get());
    let controller = storage.controller.borrow();
    assert!(!controller.journal().recovering());
    assert_eq!(controller.journal().selected()[1896], 42);
}
