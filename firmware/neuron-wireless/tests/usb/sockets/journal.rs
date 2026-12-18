mod channel;
mod colour;
mod header;
mod metadata;
mod overlap;
mod partial;
mod retry;
mod roles;
use super::bursts::with_replay_turns;
use crate::{Event, Io, address_and_configure, persistence, request};
use defy_core::focus::image::{
    ble::{self, Edit},
    eeprom::Metadata,
    journal::{Journal, Progress, Runtime},
    writer::{Completion, Failure, Input},
};
use std::{
    cell::{Cell, RefCell},
    task::Context,
};

#[derive(Default)]
struct Clock {
    idle: Cell<bool>,
    metadata: Cell<Option<Metadata>>,
    due: Cell<Metadata>,
    edit: Cell<Option<Edit<'static>>>,
    flush: Cell<bool>,
    now: Cell<u32>,
    recovering: Cell<bool>,
    active: Cell<bool>,
    polled: Cell<bool>,
    hold: Cell<Option<u64>>,
    pending: Cell<Option<u64>>,
    units: Cell<usize>,
    manual: Cell<bool>,
    markers: Cell<bool>,
    apply: Cell<Option<std::ops::Range<usize>>>,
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
    let layer = match journal.selected()[0] & 0x7f {
        0x7e | 0x7f => 0,
        layer => layer,
    };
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
            clock.idle.set(false);
            let next = if clock.markers.get() {
                controller.poll_transaction(input, now)
            } else if clock.manual.get() && clock.hold.get() == Some(clock.submitted.get() + 1) {
                controller.poll_request(input, now)
            } else {
                controller.poll_deferred(input, now)
            };
            match next {
                Progress::More => true,
                Progress::Submitted(ticket) => {
                    assert_eq!(ticket, clock.submitted.get() + 1);
                    clock.submitted.set(ticket);
                    if clock.hold.get() == Some(ticket) {
                        clock.units.set(controller.pending(ticket).unwrap().units());
                        assert!(clock.pending.replace(Some(ticket)).is_none());
                    } else {
                        if clock.markers.get() {
                            let mut request = controller.pending(ticket).unwrap();
                            assert!(request.apply(0..request.units()));
                        }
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
                Progress::Idle => {
                    clock.idle.set(true);
                    false
                }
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
    with_replay_turns(Some(&mut replay), Some(layer), |io, _, turn| {
        clock.active.set(true);
        test(io, &clock, &mut || {
            if let Some(triggers) = clock.metadata.take() {
                clock.due.set(
                    controller
                        .borrow_mut()
                        .metadata_cycle(clock.now.get(), triggers),
                );
            }
            if let Some(edit) = clock.edit.take() {
                controller
                    .borrow_mut()
                    .edit_ble(edit, clock.now.get())
                    .unwrap();
            }
            if clock.flush.take() {
                controller.borrow_mut().request_flush();
            }
            if let Some(units) = clock.apply.take() {
                let ticket = clock.pending.get().unwrap();
                assert!(clock.manual.get());
                assert!(
                    controller
                        .borrow_mut()
                        .pending(ticket)
                        .unwrap()
                        .apply(units)
                );
            }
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

pub(crate) const REQUESTS_PER_COPY: u64 = 34;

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
fn metadata_waits_survive_a_bus_reset_during_each_pending_write() {
    let none = Metadata::default();
    let name = Metadata {
        name: true,
        connection: false,
    };
    let connection = Metadata {
        name: false,
        connection: true,
    };
    for ticket in 1..=2 * REQUESTS_PER_COPY {
        let mut journal = Journal::factory();
        live(&mut journal, |io, clock, turn| {
            block_second_edit(io, clock, turn, ticket);
            clock.metadata.set(Some(Metadata {
                connection: true,
                name: true,
            }));
            io.event(Event::Reset);
            settle(turn);
            assert_eq!(clock.delay.get(), Some(400));
            clock.now.set(1200);
            clock.completed.set(Some(Completion::Success));
            settle(turn);
            assert_eq!(clock.accepted.get(), Some(true));
            io.limit_in(0x82, usize::MAX);
            address_and_configure(io, &mut || settle(turn));
            assert_eq!(
                request(io, &mut || settle(turn), "led.brightness\n"),
                b"77 "
            );
            for (now, trigger, due) in [
                (2101, name, none),
                (3101, none, none),
                (3102, none, connection),
                (4101, none, none),
                (4102, none, name),
            ] {
                clock.now.set(now);
                clock.metadata.set(Some(trigger));
                settle(turn);
                assert_eq!(clock.due.get(), due);
                assert_eq!(clock.submitted.get(), 2 * REQUESTS_PER_COPY);
                assert_eq!(clock.delay.get(), Some(1001));
            }
            clock.now.set(5102);
            settle(turn);
            assert_eq!(clock.delay.get(), Some(1));
            clock.now.set(5103);
            settle(turn);
            assert!(clock.idle.get());
            assert_eq!(clock.submitted.get(), 4 * REQUESTS_PER_COPY);
        });
        verify_brightness(&mut journal, b"77 ");
    }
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

fn restore(journal: &mut Journal, backup: &[(&str, &str)]) {
    live(journal, |io, clock, turn| {
        for (name, data) in backup {
            request(io, &mut || settle(turn), &format!("{name} {data}\n"));
        }
        request(io, &mut || settle(turn), "led.mode 0\n");
        crate::check_backup(io, &mut || settle(turn), backup, false);
        acknowledged(io, clock, turn);
        assert!(clock.ready.get());
    });
    live(journal, |io, _, turn| {
        crate::check_backup(io, &mut || settle(turn), backup, true);
    });
}

pub(crate) fn interrupted_restores(backup: &[(&str, &str)]) {
    let mut expected = Journal::factory();
    restore(&mut expected, backup);
    retry::during_save(backup, &expected);
    let (mut reference, mut prefix) = persistence::start();
    for (index, (name, data)) in backup.iter().enumerate() {
        for terminated in [false, true] {
            let mut journal = Journal::factory();
            live(&mut journal, |io, clock, turn| {
                for (name, data) in &backup[..index] {
                    request(io, &mut || settle(turn), &format!("{name} {data}\n"));
                }
                io.limit_in(0x82, 0);
                let mut line = format!("{name} {data}");
                if terminated {
                    line.push('\n');
                }
                for chunk in line.as_bytes().chunks(64) {
                    io.send(1, chunk);
                    settle(turn);
                }
                clock.now.set(1001);
                assert!((0..512).any(|_| !turn() || clock.recovering.get()));
                assert!(clock.fault.get().is_none());
                assert_eq!(io.recv(0x82), None);
            });
            if terminated {
                for byte in format!("{name} {data}").bytes() {
                    assert!(reference.focus.push(byte).is_none());
                }
                assert!(reference.focus.push(b'\n').is_some());
                defy_core::focus::image::save(&mut reference.focus, &mut prefix).unwrap();
            }
            assert!(
                journal.selected() == &prefix,
                "prefix mismatch at {name}, terminated={terminated}"
            );
            restore(&mut journal, backup);
            assert!(
                journal.selected() == expected.selected(),
                "retry mismatch at {name}"
            );
        }
    }
}

#[test]
fn full_retry_after_a_truncated_setter_or_blocked_acknowledgement() {
    let macros = format!("6 4 {}", "0 ".repeat(2046));
    let keys = format!("53980 5 {}", "65535 ".repeat(798));
    let colours = "1 2 3 4 ".repeat(445);
    let palette = "10 20 30 40 ".repeat(16);
    let combos = format!("32 {}", "1 2 0 0 0 0 0 0 4 ".repeat(32));
    let roles = format!("4 224 1 1 1 1 {}", "65535 ".repeat(768));
    interrupted_restores(&[
        ("led.brightness", "41"),
        ("macros.map", macros.trim()),
        ("superkeys.map", roles.trim()),
        ("keymap.custom", keys.trim()),
        ("combos.map", combos.trim()),
        ("palette", palette.trim()),
        ("settings.defaultLayer", "3"),
        ("colormap.map", colours.trim()),
    ]);
}

#[test]
fn channel_flush_during_either_copy_preserves_blocked_focus_and_bond_references() {
    let mut initial = *Journal::factory().selected();
    ble::replay(&mut initial).unwrap();
    ble::reconcile(&mut initial, &[21, 22, 23]);
    for ticket in 1..=2 * REQUESTS_PER_COPY {
        let mut journal = Journal::new(initial).unwrap();
        live(&mut journal, |io, clock, turn| {
            block_second_edit(io, clock, turn, ticket);
            for edit in [Edit::Channel(1), Edit::Force(true), Edit::Channel(4)] {
                clock.edit.set(Some(edit));
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket));
            }
            clock.flush.set(true);
            clock.completed.set(Some(Completion::Success));
            clock.now.set(1500);
            assert!((0..1024).any(|_| !turn()));
            assert_eq!(clock.accepted.get(), Some(true));
            assert_eq!(clock.submitted.get(), 4 * REQUESTS_PER_COPY);
            assert_eq!(clock.fault.get(), None);
            assert_eq!(clock.delay.get(), None);
            assert!(!clock.recovering.get());
            assert_eq!(io.recv(0x82), None);
        });
        let mut selected = *journal.selected();
        let state = ble::replay(&mut selected).unwrap();
        assert!(!state.initialised);
        assert_eq!(state.channel, 4);
        assert!(state.force_ble);
        assert_eq!(state.referenced, [true, true, true, false, false]);
        assert_eq!(&selected[1661..1893], &initial[1661..1893]);
        verify_brightness(&mut journal, b"77 ");
    }
}

#[test]
fn peer_reconciliation_and_force_clear_wait_for_a_frozen_channel_save() {
    let mut initial = *Journal::factory().selected();
    ble::replay(&mut initial).unwrap();
    ble::set_force(&mut initial, true);
    ble::reconcile(&mut initial, &[21, 22, 23, 24, 25]);
    let mut expected = initial;
    expected[1893] = 2;
    ble::set_force(&mut expected, false);
    let peers = &[21, 23, 25, 31, 32];
    assert_eq!(ble::reconcile(&mut expected, peers).skipped, 2);
    assert_eq!(ble::reconcile(&mut expected, peers).added, 2);
    for ticket in 1..=2 * REQUESTS_PER_COPY {
        let mut journal = Journal::new(initial).unwrap();
        live(&mut journal, |io, clock, turn| {
            clock.hold.set(Some(ticket));
            clock.edit.set(Some(Edit::Channel(2)));
            clock.flush.set(true);
            settle(turn);
            assert_eq!(clock.pending.get(), Some(ticket));
            let list = Edit::Peers {
                expected: peers.len(),
                ids: Some(peers),
            };
            for edit in [list, Edit::Force(false), list] {
                clock.now.set(57);
                clock.edit.set(Some(edit));
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket));
            }
            assert_eq!(
                request(io, &mut || settle(turn), "led.brightness\n"),
                b"255 "
            );
            clock.now.set(499);
            clock.completed.set(Some(Completion::Success));
            settle(turn);
            assert_eq!(clock.submitted.get(), 2 * REQUESTS_PER_COPY);
            assert_eq!(clock.delay.get(), Some(559));
            clock.now.set(1058);
            settle(turn);
            assert_eq!(clock.submitted.get(), 4 * REQUESTS_PER_COPY);
            assert!(clock.idle.get());
        });
        assert!(journal.selected() == &expected, "ticket {ticket}");
    }
}

#[test]
fn queued_peer_edits_use_the_selected_channel_without_extending_the_deadline_on_repeats() {
    const NAME: &[u8; 32] = &[0x77; 32];
    const CONNECTION: Edit<'static> = Edit::Connection {
        id: 15,
        address: [0x34; 6],
    };
    let mut initial = *Journal::factory().selected();
    ble::replay(&mut initial).unwrap();
    let mut expected = initial;
    expected[1661..1663].copy_from_slice(&15u16.to_le_bytes());
    expected[1663..1669].fill(0x34);
    expected[1669..1701].fill(0x77);
    expected[1709..1741].fill(0x33);
    expected[1893] = 1;
    expected[1896] = 77;
    for ticket in 1..=2 * REQUESTS_PER_COPY {
        let mut journal = Journal::new(initial).unwrap();
        live(&mut journal, |io, clock, turn| {
            block_second_edit(io, clock, turn, ticket);
            for edit in [
                CONNECTION,
                Edit::Name(NAME),
                Edit::Channel(1),
                Edit::Name(&[0x33; 32]),
            ] {
                clock.edit.set(Some(edit));
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket));
            }
            clock.now.set(1300);
            clock.completed.set(Some(Completion::Success));
            settle(turn);
            assert_eq!(clock.submitted.get(), 2 * REQUESTS_PER_COPY);
            clock.now.set(2100);
            clock.edit.set(Some(Edit::Name(&[0x33; 32])));
            settle(turn);
            assert_eq!(clock.delay.get(), Some(2));
            clock.now.set(2102);
            settle(turn);
            assert!(clock.idle.get());
            assert_eq!(clock.submitted.get(), 4 * REQUESTS_PER_COPY);
            assert_eq!(io.recv(0x82), None);
        });
        assert!(journal.selected() == &expected, "ticket {ticket}");
        verify_brightness(&mut journal, b"77 ");
    }
}
