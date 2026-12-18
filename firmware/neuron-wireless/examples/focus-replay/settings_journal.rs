use super::*;
use image::{
    journal::{Journal, Progress, Runtime},
    writer::Input,
};

#[inline(always)]
fn arrive() {
    inject();
    interrupt::TWISPI1.pend();
    interrupt::GPIOTE.pend();
}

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

pub(crate) enum Work {
    Save(u64),
    Repair { expected: u8, ctrl_first: bool },
}

#[inline(never)]
pub(crate) fn wired(
    focus: &mut Focus,
    controller: image::journal::Controller<'_>,
    arrival: Arrival,
    work: Work,
) {
    use core::cell::Cell;
    let (cut, expected_cdc) = match work {
        Work::Save(cut) => (cut, None),
        Work::Repair { expected, .. } => {
            let reply: &[u8] = match expected {
                255 => b"255 \r\n.\r\n",
                42 => b"42 \r\n.\r\n",
                61 => b"61 \r\n.\r\n",
                _ => unreachable!(),
            };
            (0, Some(reply))
        }
    };
    let storage = crate::storage::Storage::<true>::new(controller, cut);
    let mut session = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        storage.service(input, cx)
    });
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    const LATER: bool = option_env!("DEFY_SETTINGS_LATER").is_some();
    let traffic = Traffic {
        expected_cdc,
        verify_cdc: if expected_cdc.is_some() {
            None
        } else {
            option_env!("DEFY_SETTINGS_AUDIT").map(|_| verify_reply as fn(usize, &[u8]))
        },
        ..Default::default()
    };
    let mut usb = Usb::new([0; 2], &events, &Power);
    usb.set_replay_focus(&mut session);
    let mut transport = pin!(usb.run_replay(DriverMock {
        traffic: &traffic,
        next_in: 0
    }));
    let mut matrices = [1, 2].map(|id| {
        [0, 0x0f, 0xff].map(|bits| frames::frame(id, defy_protocol::HAS_KEYS, &[bits; 5], 1))
    });
    if matches!(work, Work::Repair { .. }) {
        for (index, keys) in [[0, 0, 0, 0, 1], [0, 4, 0, 0, 0]].iter().enumerate() {
            matrices[index][1] = frames::frame(index as u8 + 1, defy_protocol::HAS_KEYS, keys, 1);
        }
    }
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
    let mut service = || {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
    };
    if let Work::Repair { ctrl_first, .. } = work {
        return repair(&storage, &traffic, ctrl_first, |now, chord| {
            for (i, frame) in [&left, &right].into_iter().enumerate() {
                frame.set(match chord {
                    Some(keys) => &matrices[i][usize::from(keys[i])][..34],
                    None => &[2, 1],
                });
            }
            clock.set(now);
            bridge.tick(now, [true; 2]);
            wired_turn(&storage, arrival, &mut poll, &mut service);
        });
    }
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
    traffic.input.set(if LATER {
        b"macros.map\nled.brightness 61\nled.brightness\n"
    } else {
        b"macros.map\n"
    });
    let mut turns = 0;
    let mut blocked_at = None;
    let mut edited_at = None;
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
        let blocked = LATER && turn >= 10 && storage.boundary.get() < 71;
        traffic.pause.set(blocked);
        wired_turn(&storage, arrival, &mut poll, &mut service);
        if storage.interrupted() {
            return;
        }
        if blocked {
            let length = traffic.output_len.get();
            assert!(length > 5 && length < 4106);
            assert_eq!(*blocked_at.get_or_insert(length), length);
        }
        if LATER && traffic.output_len.get() >= 4111 && edited_at.is_none() {
            assert!(storage.controller.borrow().journal().recovering());
            edited_at = Some(storage.clock.get());
        }
        turns += 1;
        if storage.tickets.get() == 70 && (storage.idle.get() || (LATER && turns == 490)) {
            break;
        }
    }
    finish();
    assert_eq!(storage.idle.get(), !LATER);
    assert_eq!(storage.boundary.get(), 142);
    assert_eq!(traffic.output_len.get(), if LATER { 4119 } else { 4106 });
    assert_eq!(blocked_at.is_some(), LATER);
    assert_eq!(edited_at.is_some(), LATER);
    assert!(traffic.input.get().is_empty());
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
    if cut == 0 {
        crate::memory::print(format_args!(
            "drain={last} reports={} total={} held={}",
            traffic.keyboard_reports.get(),
            traffic.reports.get(),
            traffic.keys_down.get()
        ));
    }
    assert_eq!(traffic.keyboard_reports.get(), 452);
    assert_eq!(last, if stall { 97 } else { 49 });
    assert!(!traffic.keys_down.get());
    assert!(!storage.controller.borrow().journal().recovering());
    assert_eq!(storage.controller.borrow().journal().selected()[1896], 42);
    if let Some(edited) = edited_at {
        storage.clock.set(edited + 1000);
        storage.begin_turn(false);
        poll();
        assert_eq!(storage.tickets.get(), 70);
        begin();
        let mut later_turns = 0;
        clock.set(clock.get() + 128);
        for turn in 0..512 {
            storage.clock.set(edited + 1001 + turn);
            left.set(&[2, 1]);
            right.set(&[2, 1]);
            clock.set(clock.get() + 1);
            wired_turn(&storage, arrival, &mut poll, &mut service);
            if storage.interrupted() {
                return;
            }
            later_turns += 1;
            if storage.idle.get() {
                break;
            }
        }
        finish();
        assert_eq!(cut, 0);
        assert_eq!(later_turns, 490);
        assert!(storage.idle.get());
        assert_eq!(storage.tickets.get(), 140);
        assert_eq!(storage.boundary.get(), 284);
        assert_eq!(traffic.keyboard_reports.get(), 452);
        let controller = storage.controller.borrow();
        assert!(!controller.journal().recovering());
        assert_eq!(controller.journal().selected()[1896], 61);
        crate::memory::print(format_args!(
            "later edit accepted at {} blocked after {} bytes",
            edited - 1001,
            blocked_at.unwrap()
        ));
    }
}

#[inline(always)]
fn wired_turn(
    storage: &crate::storage::Storage<'_, true>,
    arrival: Arrival,
    poll: &mut impl FnMut(),
    service: &mut impl FnMut(),
) {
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
}

fn verify_reply(offset: usize, bytes: &[u8]) {
    for (index, byte) in (offset..).zip(bytes) {
        let expected = match index {
            0..5 => b"\r\n.\r\n"[index],
            5..4101 => b"0 "[(index - 5) % 2],
            _ => b"\r\n.\r\n\r\n.\r\n61 \r\n.\r\n"[index - 4101],
        };
        assert_eq!(*byte, expected);
    }
}

#[inline(never)]
pub(crate) fn cuts(runtime: &mut Runtime, slot: &mut core::mem::MaybeUninit<Journal>) {
    assert!(option_env!("DEFY_SETTINGS_LATER").is_some());
    let mut expected = *Journal::factory_in(slot).selected();
    let mut checked = 0;
    for arrival in [Arrival::Combined, Arrival::Usb, Arrival::Storage] {
        for ctrl_first in [false, true] {
            for cut in 1..=284 {
                let journal = Journal::factory_in(slot);
                *runtime = Runtime::default();
                let (focus, controller) = runtime.open(journal).unwrap();
                wired(focus, controller, arrival, Work::Save(cut));
                expected[1896] = match cut {
                    1..=70 => 255,
                    71..=212 => 42,
                    _ => 61,
                };
                assert_eq!(journal.recovering(), matches!(cut, 71..142 | 213..284));
                assert!(journal.selected() == &expected);
                *runtime = Runtime::default();
                let (focus, controller) = runtime.open(journal).unwrap();
                wired(
                    focus,
                    controller,
                    arrival,
                    Work::Repair {
                        expected: expected[1896],
                        ctrl_first,
                    },
                );
                assert!(!journal.recovering());
                assert!(journal.selected() == &expected);
                checked += 1;
            }
        }
    }
    crate::memory::print(format_args!("wired recovered {checked} interrupted saves"));
}

#[inline(never)]
fn repair(
    storage: &crate::storage::Storage<'_, true>,
    traffic: &Traffic,
    ctrl_first: bool,
    mut turn: impl FnMut(u32, Option<[bool; 2]>),
) {
    traffic.input.set(b"led.brightness\n");
    let mut baseline = 0;
    let mut observed = 0;
    let chords = [
        [true, false],
        [true, true],
        [!ctrl_first, ctrl_first],
        [false, false],
    ];
    for now in 0..512 {
        storage.clock.set(now);
        if now == 8 {
            assert!(traffic.initial_layer.get());
            baseline = traffic.keyboard_reports.get();
            assert!(!traffic.keys_down.get());
        }
        traffic.pause.set(now < 16);
        traffic.blocked.set((8..16).contains(&now));
        let chord =
            ((9..=15).contains(&now) && now % 2 == 1).then(|| chords[(now as usize - 9) / 2]);
        turn(now, chord);
        if now < 16 {
            assert_eq!(traffic.output_len.get(), 0);
        }
        if now >= 8 && traffic.keyboard_reports.get() != baseline + observed {
            let [ctrl, p] = chords[observed];
            let mut keys = [0u8; 30];
            keys[0] = 1;
            keys[1] = u8::from(ctrl);
            keys[4] = if p { 8 } else { 0 };
            assert_eq!(traffic.keyboard.get(), keys);
            observed += 1;
            assert_eq!(traffic.keyboard_reports.get(), baseline + observed);
        }
        if now >= 32 && storage.idle.get() {
            break;
        }
    }
    assert!(storage.idle.get());
    assert_eq!(observed, 4);
    assert!(traffic.blocked_polls.get() > 0);
    assert!(!traffic.keys_down.get());
    assert_eq!(
        traffic.output_len.get(),
        traffic.expected_cdc.unwrap().len()
    );
    assert_eq!(traffic.replies.get(), 1);
}
