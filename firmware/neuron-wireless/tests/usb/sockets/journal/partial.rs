use super::*;

const COPY: u64 = REQUESTS_PER_COPY;

fn previous() -> Journal {
    let mut journal = Journal::factory();
    live(&mut journal, |io, clock, turn| {
        request(io, &mut || settle(turn), "led.brightness 61\n");
        clock.now.set(1001);
        settle(turn);
        assert!(clock.idle.get());
        assert_eq!(clock.submitted.get(), 2 * COPY);
    });
    journal
}

#[test]
fn partial_effects_and_false_success_preserve_newer_edits_with_blocked_cdc() {
    let initial = previous();
    for ticket in [1, 2, COPY, COPY + 1, COPY + 2, 2 * COPY] {
        for outcome in [
            Completion::Rejected,
            Completion::Failed,
            Completion::Success,
        ] {
            let mut journal = initial.clone();
            live(&mut journal, |io, clock, turn| {
                clock.manual.set(true);
                clock.hold.set(Some(ticket));
                request(io, &mut || settle(turn), "led.brightness 42\n");
                clock.now.set(1001);
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket));
                let prefix = match (ticket - 1) % COPY {
                    0 => 1,
                    1 => 62,
                    _ => 0,
                };
                if outcome != Completion::Rejected {
                    clock.apply.set(Some(0..prefix));
                }
                clock.now.set(1100);
                io.limit_in(0x82, 0);
                io.send(1, b"qukeys.minimumHoldTime 57\nsuperkeys.overlap 19\n");
                settle(turn);
                assert_eq!(clock.delay.get(), Some(401));
                clock.now.set(1500);
                clock.completed.set(Some(outcome));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(true));
                assert_eq!(clock.delay.get(), Some(50));
                assert_eq!(clock.recovering.get(), ticket > COPY);
                clock.now.set(1550);
                settle(turn);
                assert_eq!(clock.delay.get(), Some(551));
                assert_eq!(io.recv(0x82), None);
                clock.now.set(2101);
                settle(turn);
                assert!(clock.idle.get());
                assert_eq!(clock.fault.get(), None);
                assert_eq!(io.recv(0x82), None);
            });
            let mut expected = *initial.selected();
            expected[1896] = 42;
            expected[4458] = 57;
            expected[4471] = 57;
            assert!(
                *journal.selected() == expected,
                "ticket {ticket} {outcome:?}"
            );
            assert!(!journal.recovering());
        }
    }
}

#[test]
fn timeout_between_pages_or_words_keeps_the_selected_copy_and_cancels_a_late_ack() {
    let initial = previous();
    for copy in [0, COPY] {
        for (index, prefix) in [(1, 1), (2, 31), (COPY, 0)] {
            let ticket = copy + index;
            let mut journal = initial.clone();
            live(&mut journal, |io, clock, turn| {
                clock.manual.set(true);
                clock.hold.set(Some(ticket));
                request(io, &mut || settle(turn), "led.brightness 42\n");
                clock.now.set(1001);
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket));
                io.limit_in(0x82, 0);
                io.send(1, b"qukeys.minimumHoldTime 57\n");
                clock.apply.set(Some(0..prefix));
                clock.now.set(1500);
                settle(turn);
                assert_eq!(clock.delay.get(), Some(1));
                clock.now.set(1501);
                settle(turn);
                assert_eq!(clock.fault.get(), Some(Failure::Timeout));
                clock.completed.set(Some(Completion::Success));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(false));
                assert_eq!(clock.submitted.get(), ticket);
                assert_eq!(io.recv(0x82), None);
            });
            let mut expected = *initial.selected();
            if copy == COPY {
                expected[1896] = 42;
            }
            assert!(*journal.selected() == expected);
            live(&mut journal, |io, clock, turn| {
                assert_eq!(
                    request(io, &mut || settle(turn), "led.brightness\n"),
                    format!("{} ", expected[1896]).as_bytes()
                );
                assert!(!clock.recovering.get());
            });
            assert!(*journal.selected() == expected);
        }
    }
}

#[test]
fn emulated_reboot_requires_confirmed_marker_changes_even_if_both_copies_match() {
    let publish = COPY + 1;
    let retire = 2 * publish;
    for ticket in [publish, retire] {
        for applied in [false, true] {
            for status in [
                None,
                Some(Completion::Failed),
                Some(Completion::Rejected),
                Some(Completion::Success),
            ] {
                let mut journal = Journal::factory();
                live(&mut journal, |io, clock, turn| {
                    clock.markers.set(true);
                    clock.manual.set(true);
                    clock.hold.set(Some(ticket));
                    request(io, &mut || settle(turn), "led.brightness 77\n");
                    acknowledged(io, clock, turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    assert!(!clock.ready.get());
                    if applied {
                        clock.apply.set(Some(0..1));
                    }
                    clock.now.set(499);
                    settle(turn);
                    assert_eq!(clock.delay.get(), Some(1));
                    assert!(!clock.ready.get());
                    if let Some(result) = status {
                        clock.completed.set(Some(result));
                        settle(turn);
                        assert_eq!(clock.accepted.get(), Some(true));
                    } else {
                        clock.now.set(500);
                        settle(turn);
                        clock.completed.set(Some(Completion::Success));
                        settle(turn);
                        assert_eq!(clock.accepted.get(), Some(false));
                    }
                    let success = applied && status == Some(Completion::Success);
                    assert_eq!(clock.ready.get(), success);
                    assert_eq!(clock.submitted.get(), if success { retire } else { ticket });
                    assert_eq!(clock.fault.get().is_none(), success);
                });
                verify_brightness(
                    &mut journal,
                    if ticket == publish && !applied {
                        b"255 "
                    } else {
                        b"77 "
                    },
                );
                assert!(!journal.recovering());
            }
        }
    }
}

#[test]
fn later_edits_wait_for_both_saves_across_every_pending_request() {
    let publish = COPY + 1;
    let retire = 2 * publish;
    for ticket in 1..=retire {
        for applied in [false, true] {
            for reboot in [false, true] {
                let mut journal = Journal::factory();
                let mut expected = *journal.selected();
                expected[1896] = 77;
                expected[4458] = 57;
                expected[4471] = 19;
                live(&mut journal, |io, clock, turn| {
                    clock.markers.set(true);
                    clock.manual.set(true);
                    clock.hold.set(Some(ticket));
                    request(io, &mut || settle(turn), "led.brightness 77\n");
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    let units = clock.units.get();
                    if applied {
                        clock.apply.set(Some(0..units));
                    }
                    clock.now.set(1100);
                    request(io, &mut || settle(turn), "qukeys.minimumHoldTime 57\n");
                    clock.now.set(1200);
                    request(io, &mut || settle(turn), "superkeys.overlap 19\n");
                    if reboot {
                        acknowledged(io, clock, turn);
                    }
                    clock.now.set(1500);
                    settle(turn);
                    assert_eq!(clock.delay.get(), Some(1));
                    assert!(!clock.ready.get());
                    if !applied {
                        clock.apply.set(Some(0..units));
                    }
                    clock.hold.set(Some(retire + publish));
                    clock.completed.set(Some(Completion::Success));
                    settle(turn);
                    if !reboot {
                        assert_eq!(clock.delay.get(), Some(701));
                        assert_eq!(clock.submitted.get(), retire);
                        clock.now.set(2201);
                        settle(turn);
                    }
                    assert_eq!(clock.pending.get(), Some(retire + publish));
                    assert!(!clock.ready.get());
                    clock.apply.set(Some(0..1));
                    clock.completed.set(Some(Completion::Success));
                    settle(turn);
                    assert_eq!(clock.ready.get(), reboot);
                    assert_eq!(clock.idle.get(), !reboot);
                    assert_eq!(clock.submitted.get(), 2 * retire);
                    assert_eq!(clock.fault.get(), None);
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == &expected);
            }
        }
    }
}

#[test]
fn usb_interruptions_keep_only_accepted_edits_during_marker_waits() {
    let publish = COPY + 1;
    let retire = 2 * publish;
    for disruption in [Event::Reset, Event::Suspend, Event::PowerRemoved] {
        for ticket in [publish, retire] {
            for applied in [false, true] {
                for accepted in [false, true] {
                    for timeout in [false, true] {
                        let mut journal = Journal::factory();
                        live(&mut journal, |io, clock, turn| {
                            clock.markers.set(true);
                            clock.manual.set(true);
                            clock.hold.set(Some(ticket));
                            request(io, &mut || settle(turn), "led.brightness 42\n");
                            clock.now.set(1001);
                            settle(turn);
                            assert_eq!(clock.pending.get(), Some(ticket));
                            if applied {
                                clock.apply.set(Some(0..1));
                            }
                            clock.now.set(1100);
                            io.limit_in(0x82, 0);
                            io.send(
                                1,
                                if accepted {
                                    b"led.brightness 61\nmacros.map\n"
                                } else {
                                    b"macros.map\nled.brightness 61\n"
                                },
                            );
                            settle(turn);
                            assert_eq!(io.recv(0x82), None);
                            assert_eq!(clock.delay.get(), Some(401));
                            if matches!(disruption, Event::PowerRemoved) {
                                io.set_vbus(false);
                            } else {
                                io.event(disruption);
                            }
                            settle(turn);
                            if !timeout && !applied {
                                clock.apply.set(Some(0..1));
                            }
                            clock.now.set(if timeout { 1501 } else { 1500 });
                            clock.completed.set(Some(Completion::Success));
                            settle(turn);
                            assert_eq!(clock.accepted.get(), Some(!timeout));
                            io.limit_in(0x82, 4);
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
                                if accepted { b"61 " } else { b"42 " }
                            );
                            clock.now.set(2101);
                            settle(turn);
                            assert_eq!(clock.fault.get(), timeout.then_some(Failure::Timeout));
                            assert_eq!(
                                clock.submitted.get(),
                                if timeout {
                                    ticket
                                } else if accepted {
                                    2 * retire
                                } else {
                                    retire
                                }
                            );
                        });
                        let expected: &[u8] = if timeout && ticket == publish && !applied {
                            b"255 "
                        } else if !timeout && accepted {
                            b"61 "
                        } else {
                            b"42 "
                        };
                        verify_brightness(&mut journal, expected);
                    }
                }
            }
        }
    }
}
