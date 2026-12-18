use super::bursts::with_focus_turns;
use crate::{Event, Io, address_and_configure, persistence, request};
use defy_core::focus::image::{
    journal::{Journal, Progress, Session},
    writer::Input,
};
use std::{
    cell::{Cell, RefCell},
    task::Context,
};

#[derive(Default)]
struct Clock {
    now: Cell<u32>,
    recovering: Cell<bool>,
    active: Cell<bool>,
    polled: Cell<bool>,
}

fn live(journal: &mut Journal, test: impl FnOnce(&Io, &Clock, &mut dyn FnMut() -> bool)) {
    let clock = Clock::default();
    clock.recovering.set(journal.recovering());
    let mut session = Session::open(journal).unwrap();
    let (focus, controller) = session.split();
    let controller = RefCell::new(controller);
    let mut replay = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        if !clock.active.get() {
            return;
        }
        let mut controller = controller.borrow_mut();
        let now = clock.now.get();
        let again = if clock.polled.replace(true) {
            controller.observe(input, now)
        } else {
            match controller.poll(input, now) {
                Progress::More => true,
                Progress::Wait(_) | Progress::Idle => false,
                other => panic!("unexpected storage event {other:?}"),
            }
        };
        clock.recovering.set(controller.journal().recovering());
        if again {
            cx.waker().wake_by_ref();
        }
    });
    with_focus_turns(Some(&mut replay), |io, _, turn| {
        clock.active.set(true);
        test(io, &clock, &mut || {
            clock.polled.set(false);
            turn()
        });
    });
}

fn settle(turn: &mut dyn FnMut() -> bool) {
    assert!((0..512).any(|_| !turn()));
}

fn edit_and_interrupt(journal: &mut Journal) {
    live(journal, |io, clock, turn| {
        request(io, &mut || settle(turn), "led.brightness 44\n");
        io.limit_in(0x82, 0);
        io.send(1, b"macros.map\nled.brightness 66\n");
        settle(turn);
        clock.now.set(1001);
        assert!((0..256).any(|_| {
            assert!(turn());
            clock.recovering.get()
        }));
        assert_eq!(io.recv(0x82), None);
    });
    assert!(journal.recovering());
}

#[test]
fn interrupted_recovery_drops_uncommitted_edits_and_preserves_the_selected_settings() {
    let (_, pages) = persistence::start();
    let mut source = Journal::new(pages).unwrap();
    edit_and_interrupt(&mut source);
    let expected = *source.selected();
    const REPAIR_POLLS: usize = 131;
    for turns in 0..=REPAIR_POLLS {
        let mut journal = source.clone();
        live(&mut journal, |io, clock, turn| {
            io.limit_in(0x82, 0);
            io.send(1, b"led.brightness 77\n");
            for _ in 0..turns {
                turn();
            }
            assert_eq!(io.recv(0x82), None);
            assert_eq!(clock.recovering.get(), turns < REPAIR_POLLS);
        });
        assert!(journal.selected() == &expected);
        live(&mut journal, |io, clock, turn| {
            assert_eq!(
                request(io, &mut || settle(turn), "led.brightness\n"),
                b"44 "
            );
            assert!(!clock.recovering.get());
            clock.now.set(5000);
            settle(turn);
        });
        assert!(!journal.recovering());
        assert!(journal.selected() == &expected);
    }
}

#[test]
fn blocked_edit_survives_bus_reset_during_journal_repair() {
    let (_, pages) = persistence::start();
    let mut journal = Journal::new(pages).unwrap();
    edit_and_interrupt(&mut journal);
    live(&mut journal, |io, clock, turn| {
        io.limit_in(0x82, 0);
        io.send(1, b"led.brightness 77\nled.brightness 99\n");
        for _ in 0..48 {
            assert!(turn());
        }
        assert!(clock.recovering.get());
        io.event(Event::Reset);
        settle(turn);
        io.limit_in(0x82, 4);
        address_and_configure(io, &mut || settle(turn));
        assert!(!clock.recovering.get());
        assert_eq!(io.recv(0x82), None);
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            b"77 "
        );
        clock.now.set(1000);
        assert!(!turn());
        clock.now.set(1001);
        assert!((0..256).any(|_| {
            assert!(turn());
            clock.recovering.get()
        }));
    });
    assert!(journal.recovering());
    live(&mut journal, |io, clock, turn| {
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            b"77 "
        );
        assert!(!clock.recovering.get());
    });
}
