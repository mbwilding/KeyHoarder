use super::bursts::with_replay_turns;
use crate::{Event, Io, address_and_configure, persistence, request};
use defy_core::focus::image::{
    journal::{Journal, Progress, Runtime},
    writer::{Completion, Failure, Input},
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
    hold: Cell<Option<u64>>,
    pending: Cell<Option<u64>>,
    completed: Cell<Option<Completion>>,
    accepted: Cell<Option<bool>>,
    delay: Cell<Option<u32>>,
    fault: Cell<Option<Failure>>,
    submitted: Cell<u64>,
    reboot: Cell<bool>,
    ready: Cell<bool>,
}

fn live(journal: &mut Journal, test: impl FnOnce(&Io, &Clock, &mut dyn FnMut() -> bool)) {
    let clock = Clock::default();
    clock.recovering.set(journal.recovering());
    let mut runtime = Runtime::default();
    let (focus, controller) = runtime.open(journal).unwrap();
    let controller = RefCell::new(controller);
    let mut replay = (focus, |input: &mut Input<'_>, cx: &mut Context<'_>| {
        if !clock.active.get() {
            return;
        }
        let mut controller = controller.borrow_mut();
        let now = clock.now.get();
        let reboot = matches!(input, Input::Reboot(_));
        clock.reboot.set(reboot);
        let again = if clock.polled.replace(true) {
            controller.observe(input, now)
        } else {
            clock.delay.set(None);
            match controller.poll_deferred(input, now) {
                Progress::More => true,
                Progress::Submitted(ticket) => {
                    assert_eq!(ticket, clock.submitted.get() + 1);
                    clock.submitted.set(ticket);
                    if clock.hold.get() == Some(ticket) {
                        assert!(clock.pending.replace(Some(ticket)).is_none());
                    } else {
                        assert!(controller.complete(now, ticket, Completion::Success));
                    }
                    true
                }
                Progress::Wait(delay) => {
                    clock.delay.set(Some(delay));
                    false
                }
                Progress::Fault(reason) => {
                    clock.fault.set(Some(reason));
                    false
                }
                Progress::Idle => false,
                Progress::ResetReady => {
                    assert!(reboot);
                    assert!(!controller.journal().recovering());
                    assert!(clock.pending.get().is_none());
                    clock.ready.set(true);
                    false
                }
            }
        };
        clock.recovering.set(controller.journal().recovering());
        if again {
            cx.waker().wake_by_ref();
        }
    });
    with_replay_turns(Some(&mut replay), true, |io, _, turn| {
        clock.active.set(true);
        test(io, &clock, &mut || {
            if let Some(result) = clock.completed.take() {
                let ticket = clock.pending.take().unwrap();
                let accepted = controller
                    .borrow_mut()
                    .complete(clock.now.get(), ticket, result);
                clock.accepted.set(Some(accepted));
            }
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

const REQUESTS_PER_COPY: u64 = 34;

fn block_second_edit(io: &Io, clock: &Clock, turn: &mut dyn FnMut() -> bool, ticket: u64) {
    clock.hold.set(Some(ticket));
    request(io, &mut || settle(turn), "led.brightness 44\n");
    clock.now.set(1001);
    settle(turn);
    assert_eq!(clock.pending.get(), Some(ticket));
    assert_eq!(clock.delay.get(), Some(500));
    clock.now.set(1101);
    io.limit_in(0x82, 0);
    io.send(1, b"led.brightness 77\nled.brightness 99\n");
    settle(turn);
    assert_eq!(clock.delay.get(), Some(400));
    assert_eq!(clock.recovering.get(), ticket > REQUESTS_PER_COPY);
    assert_eq!(io.recv(0x82), None);
}

#[test]
fn a_lost_callback_preserves_the_last_published_snapshot_until_restart() {
    for ticket in 1..=2 * REQUESTS_PER_COPY {
        let mut journal = Journal::factory();
        live(&mut journal, |io, clock, turn| {
            block_second_edit(io, clock, turn, ticket);
            clock.now.set(1501);
            settle(turn);
            assert_eq!(clock.fault.get(), Some(Failure::Timeout));
            clock.completed.set(Some(Completion::Success));
            settle(turn);
            assert_eq!(clock.accepted.get(), Some(false));
            io.event(Event::Reset);
            settle(turn);
            io.limit_in(0x82, 4);
            address_and_configure(io, &mut || settle(turn));
            clock.now.set(9000);
            assert_eq!(
                request(io, &mut || settle(turn), "led.brightness\n"),
                b"77 "
            );
            assert_eq!(clock.submitted.get(), ticket);
        });
        assert_eq!(journal.recovering(), ticket > REQUESTS_PER_COPY);
        let selected = *journal.selected();
        live(&mut journal, |io, clock, turn| {
            let expected: &[u8] = if ticket > REQUESTS_PER_COPY {
                b"44 "
            } else {
                b"255 "
            };
            assert_eq!(
                request(io, &mut || settle(turn), "led.brightness\n"),
                expected
            );
            assert!(!clock.recovering.get());
            let rewrite = ticket > REQUESTS_PER_COPY && ticket < 2 * REQUESTS_PER_COPY;
            assert_eq!(
                clock.submitted.get(),
                if rewrite { REQUESTS_PER_COPY } else { 0 }
            );
        });
        assert!(journal.selected() == &selected);
    }
}

#[test]
fn delayed_success_or_a_retry_saves_the_pending_edit_after_both_copies() {
    for result in [Completion::Success, Completion::Failed] {
        for ticket in 1..=2 * REQUESTS_PER_COPY {
            let mut journal = Journal::factory();
            live(&mut journal, |io, clock, turn| {
                block_second_edit(io, clock, turn, ticket);
                clock.now.set(1500);
                clock.completed.set(Some(result));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(true));
                if result == Completion::Failed {
                    assert_eq!(clock.recovering.get(), ticket > REQUESTS_PER_COPY);
                    assert_eq!(clock.delay.get(), Some(50));
                    clock.now.set(1550);
                    settle(turn);
                }
                assert!(!clock.recovering.get());
                assert_eq!(clock.delay.get(), Some(2102 - clock.now.get()));
                clock.now.set(2102);
                settle(turn);
                assert_eq!(clock.delay.get(), None);
                assert_eq!(clock.fault.get(), None);
                assert!(!clock.recovering.get());
                assert_eq!(io.recv(0x82), None);
            });
            live(&mut journal, |io, _, turn| {
                assert_eq!(
                    request(io, &mut || settle(turn), "led.brightness\n"),
                    b"77 "
                );
            });
        }
    }
}

const CONFIRM: &[u8] = b"bootloader.reboot confirm\nled.brightness 99\n";

fn acknowledged(io: &Io, clock: &Clock, turn: &mut dyn FnMut() -> bool) {
    io.send(1, CONFIRM);
    settle(turn);
    assert_eq!(io.recv(0x82).unwrap(), b"\r\n.\r\n");
    assert_eq!(io.recv(0x82), None);
    assert!(clock.reboot.get());
}

fn verify_brightness(journal: &mut Journal, expected: &[u8]) {
    live(journal, |io, clock, turn| {
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            expected
        );
        assert!(!clock.reboot.get());
    });
}

#[test]
fn acknowledged_reboot_flushes_without_debounce_and_stops_trailing_input() {
    for repair in [false, true] {
        let mut journal = Journal::factory();
        if repair {
            edit_and_interrupt(&mut journal);
        }
        live(&mut journal, |io, clock, turn| {
            io.send(
                1,
                b"led.brightness 77\nbootloader.reboot confirm\nled.brightness 99\n",
            );
            settle(turn);
            for _ in 0..2 {
                assert_eq!(io.recv(0x82).unwrap(), b"\r\n.\r\n");
            }
            assert_eq!(io.recv(0x82), None);
            assert!(clock.ready.get());
            assert_eq!(clock.submitted.get(), if repair { 102 } else { 68 });
        });
        verify_brightness(&mut journal, b"77 ");
    }
}

#[test]
fn reset_before_reboot_acknowledgement_does_not_force_a_save() {
    let mut journal = Journal::factory();
    live(&mut journal, |io, clock, turn| {
        request(io, &mut || settle(turn), "led.brightness 77\n");
        io.limit_in(0x82, 0);
        io.send(1, CONFIRM);
        settle(turn);
        assert!(!clock.reboot.get());
        assert_eq!(io.recv(0x82), None);
        io.event(Event::Reset);
        settle(turn);
        io.limit_in(0x82, 4);
        address_and_configure(io, &mut || settle(turn));
        assert_eq!(clock.delay.get(), Some(1001));
        assert_eq!(clock.submitted.get(), 0);
        assert!(!clock.ready.get());
        assert_eq!(
            request(io, &mut || settle(turn), "led.brightness\n"),
            b"77 "
        );
    });
}

#[test]
fn reboot_waits_for_every_callback_and_fails_closed_at_timeout() {
    for timeout in [false, true] {
        for ticket in 1..=2 * REQUESTS_PER_COPY {
            let mut journal = Journal::factory();
            live(&mut journal, |io, clock, turn| {
                clock.hold.set(Some(ticket));
                request(io, &mut || settle(turn), "led.brightness 77\n");
                acknowledged(io, clock, turn);
                assert!(!clock.ready.get());
                assert_eq!(clock.pending.get(), Some(ticket));
                clock.now.set(499);
                settle(turn);
                assert!(!clock.ready.get());
                if timeout {
                    clock.now.set(500);
                    settle(turn);
                    assert_eq!(clock.fault.get(), Some(Failure::Timeout));
                }
                clock.completed.set(Some(Completion::Success));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(!timeout));
                assert_eq!(clock.ready.get(), !timeout);
                assert_eq!(io.recv(0x82), None);
            });
            if !timeout {
                verify_brightness(&mut journal, b"77 ");
            }
        }
    }
}

#[test]
fn disconnect_cancels_acknowledged_reboot_without_cancelling_the_save() {
    for disruption in [Event::Reset, Event::Suspend, Event::PowerRemoved] {
        for ticket in 1..=2 * REQUESTS_PER_COPY {
            let mut journal = Journal::factory();
            live(&mut journal, |io, clock, turn| {
                clock.hold.set(Some(ticket));
                request(io, &mut || settle(turn), "led.brightness 77\n");
                acknowledged(io, clock, turn);
                assert_eq!(clock.pending.get(), Some(ticket));
                if matches!(disruption, Event::PowerRemoved) {
                    io.set_vbus(false);
                } else {
                    io.event(disruption);
                }
                settle(turn);
                assert!(!clock.reboot.get());
                clock.now.set(499);
                clock.completed.set(Some(Completion::Success));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(true));
                assert_eq!(clock.submitted.get(), 2 * REQUESTS_PER_COPY);
                assert!(!clock.ready.get());
                if matches!(disruption, Event::Suspend) {
                    io.event(Event::Resume);
                    settle(turn);
                    crate::released(io);
                } else {
                    if matches!(disruption, Event::PowerRemoved) {
                        io.set_vbus(true);
                        settle(turn);
                        io.event(Event::Reset);
                    }
                    address_and_configure(io, &mut || settle(turn));
                }
                assert_eq!(io.recv(0x82), None);
                assert_eq!(
                    request(io, &mut || settle(turn), "led.brightness\n"),
                    b"77 "
                );
                request(io, &mut || settle(turn), "led.brightness 88\n");
                assert_eq!(clock.delay.get(), Some(1001));
                assert!(!clock.ready.get());
            });
            verify_brightness(&mut journal, b"77 ");
        }
    }
}
