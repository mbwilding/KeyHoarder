use super::*;
use crate::macro_scan;
use dygma_protocol::HAS_KEYS;
use dygma_split_link::wired::Port;
use focus_protocol::image;
use hid_reports::Key;

fn send(halves: &[super::super::Half; 2], port: Port, down: u8, turn: &mut dyn FnMut() -> bool) {
    let half = &halves[port.index()];
    half.request.set(Some(vec![2, 1]));
    turn();
    assert_eq!(*half.armed.borrow(), [2, 0x80]);
    half.request.set(Some(crate::typing::frame(
        port,
        HAS_KEYS,
        &[&[down, 0, 0, 0, 0]],
    )));
    settle(turn);
}

const PUBLISH: u64 = REQUESTS_PER_COPY + 1;
const OLD: &str = "macros.map 8 4 0 6 5 2 0 10 7 5 0 0\n";

fn replace_and_save(previous: &Journal, command: &str) -> Journal {
    let mut updated = previous.clone();
    live(&mut updated, |io, clock, turn| {
        request(io, &mut || settle(turn), command);
        clock.now.set(1001);
        settle(turn);
        assert!(clock.idle.get());
    });
    assert!(updated.selected() != previous.selected());
    updated
}

fn saved(command: &str) -> Journal {
    let mut journal = Journal::factory();
    live(&mut journal, |io, clock, turn| {
        request(io, &mut || settle(turn), OLD);
        if command != OLD {
            request(io, &mut || settle(turn), command);
        }
        clock.now.set(1001);
        settle(turn);
        assert!(clock.idle.get());
    });
    journal
}

#[test]
fn replacement_releases_a_waiting_macro_and_restarts_only_published_programs() {
    let original = saved(OLD);
    for (command, replacement) in [
        ("macros.map 8 6 0 0\n", None),
        ("macros.map 8 6 0 8 7 0 0\n", Some(1 << 7)),
    ] {
        let updated = saved(command);
        for ticket in 1..=2 * PUBLISH {
            for applied in [false, true] {
                let mut journal = original.clone();
                live_input(&mut journal, |io, events, _, clock, turn| {
                    clock.markers.set(true);
                    clock.manual.set(true);
                    clock.hold.set(Some(ticket));
                    request(io, &mut || settle(turn), "macros.trigger 1\n");
                    macro_scan(io, events, &mut || settle(turn), 1, Some(1 << 5));
                    io.limit_in(0x83, 0);
                    io.limit_in(0x82, 0);
                    io.send(1, command.as_bytes());
                    settle(turn);
                    macro_scan(io, events, &mut || settle(turn), 2, None);
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    if applied {
                        clock.apply.set(Some(0..clock.units.get()));
                        settle(turn);
                    }
                    io.limit_in(0x83, 1);
                    macro_scan(io, events, &mut || settle(turn), 3, Some(0));
                    macro_scan(io, events, &mut || settle(turn), 4, None);
                    assert_eq!(io.recv(0x82), None);
                    assert!(clock.fault.get().is_none());
                });
                let published = ticket - 1 + u64::from(applied) >= PUBLISH;
                let expected = if published { &updated } else { &original };
                assert!(journal.selected() == expected.selected());
                live_input(&mut journal, |io, events, _, _, turn| {
                    let mut poll = || settle(turn);
                    request(io, &mut poll, "macros.trigger 1\n");
                    let key = if published { replacement } else { Some(1 << 5) };
                    macro_scan(io, events, &mut poll, 1, key);
                    macro_scan(
                        io,
                        events,
                        &mut poll,
                        2,
                        if published { key.map(|_| 0) } else { None },
                    );
                    macro_scan(io, events, &mut poll, 12, (!published).then_some(0));
                    macro_scan(io, events, &mut poll, 13, None);
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == expected.selected());
            }
        }
    }
}

#[test]
fn cancelling_during_publication_preserves_both_physical_release_orders() {
    use crate::lighting::{keyboard_reports, map_keys};
    let mut original = saved(OLD);
    live(&mut original, |io, clock, turn| {
        let mut keys = [0; 16];
        keys[0] = Key::B as u16;
        keys[15] = Key::A as u16;
        map_keys(io, &mut || settle(turn), &keys);
        clock.now.set(1001);
        settle(turn);
        assert!(clock.idle.get());
    });
    const A: u8 = 1 << (Key::A as u8);
    const B: u8 = 1 << (Key::B as u8);
    let updated = replace_and_save(&original, "macros.map 8 6 0 0\n");
    for ticket in 1..=2 * PUBLISH {
        for left_first in [false, true] {
            for applied in [false, true] {
                let mut journal = original.clone();
                live_input(&mut journal, |io, events, halves, clock, turn| {
                    clock.markers.set(true);
                    clock.manual.set(true);
                    clock.hold.set(Some(ticket));

                    events.tick(1);
                    send(halves, Port::Two, 1, turn);
                    keyboard_reports(io, &mut || settle(turn), &[(0, B)]);
                    send(halves, Port::One, 1, turn);
                    keyboard_reports(io, &mut || settle(turn), &[(0, A | B)]);
                    request(io, &mut || settle(turn), "macros.trigger 1\n");
                    events.tick(2);
                    keyboard_reports(io, &mut || settle(turn), &[(0, A), (0, A | B)]);
                    io.limit_in(0x83, 0);
                    io.limit_in(0x82, 0);
                    io.send(1, b"macros.map 8 6 0 0\n");
                    settle(turn);
                    events.tick(3);
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    if applied {
                        clock.apply.set(Some(0..clock.units.get()));
                        settle(turn);
                    }
                    let order = if left_first {
                        [Port::Two, Port::One]
                    } else {
                        [Port::One, Port::Two]
                    };
                    for (index, port) in order.into_iter().enumerate() {
                        events.tick(4 + index as u32);
                        send(halves, port, 0, turn);
                    }
                    settle(turn);
                    io.limit_in(0x83, 1);
                    settle(turn);
                    events.tick(6);
                    keyboard_reports(
                        io,
                        &mut || settle(turn),
                        &[(0, if left_first { A } else { B }), (0, 0)],
                    );
                    events.tick(20);
                    keyboard_reports(io, &mut || settle(turn), &[]);
                    assert_eq!(io.recv(0x82), None);
                });
                let published = ticket - 1 + u64::from(applied) >= PUBLISH;
                let expected = if published { &updated } else { &original };
                assert!(journal.selected() == expected.selected());
            }
        }
    }
}

#[test]
fn only_complete_valid_tables_cancel_before_the_acknowledgement() {
    let original = saved(OLD);
    for length in [7, 31, 32, 2048] {
        let line = format!("macros.map 8 6 0 8 7 0 {}", "0 ".repeat(length - 7));
        for (end, accepted) in [("0", false), ("256\n", false), ("0\n", true)] {
            let mut journal = original.clone();
            live_input(&mut journal, |io, events, _, clock, turn| {
                request(io, &mut || settle(turn), "macros.trigger 1\n");
                macro_scan(io, events, &mut || settle(turn), 1, Some(1 << 5));
                io.limit_in(0x82, 0);
                for packet in line.as_bytes().chunks(64) {
                    io.send(1, packet);
                }
                settle(turn);
                macro_scan(io, events, &mut || settle(turn), 2, None);
                io.send(1, end.as_bytes());
                settle(turn);
                macro_scan(io, events, &mut || settle(turn), 3, accepted.then_some(0));
                macro_scan(
                    io,
                    events,
                    &mut || settle(turn),
                    12,
                    (!accepted).then_some(0),
                );
                clock.now.set(1001);
                settle(turn);
                assert_eq!(io.recv(0x82), None);
                assert_eq!(
                    clock.submitted.get(),
                    if accepted { 2 * REQUESTS_PER_COPY } else { 0 }
                );
                io.event(Event::Reset);
                settle(turn);
                io.limit_in(0x82, 1);
                address_and_configure(io, &mut || settle(turn));
                assert_eq!(io.recv(0x82), None);
                macro_scan(io, events, &mut || settle(turn), 19, None);
                request(io, &mut || settle(turn), "macros.trigger 1\n");
                macro_scan(
                    io,
                    events,
                    &mut || settle(turn),
                    20,
                    Some(if accepted { 1 << 7 } else { 1 << 5 }),
                );
                macro_scan(io, events, &mut || settle(turn), 21, accepted.then_some(0));
                macro_scan(
                    io,
                    events,
                    &mut || settle(turn),
                    31,
                    (!accepted).then_some(0),
                );
            });
            assert_eq!(journal.selected() != original.selected(), accepted);
        }
    }
}

#[test]
fn blocked_replacement_recovers_only_delivered_lens_state_and_drops_queued_trigger() {
    use crate::lighting::lens;
    let old = saved("macros.map 3 211 98 3 68 43 2 3 232 0 0\n");
    let updated = replace_and_save(&old, "macros.map 8 4 0 0\n");
    for ticket in [PUBLISH, 2 * PUBLISH] {
        for delivered in 0..=2 {
            for event in [Event::Reset, Event::Suspend, Event::PowerRemoved] {
                let mut journal = old.clone();
                live_input(&mut journal, |io, events, _, clock, turn| {
                    clock.markers.set(true);
                    clock.hold.set(Some(ticket));
                    request(io, &mut || settle(turn), "macros.trigger 0\n");
                    io.limit_in(0x83, delivered);
                    for now in 1..6 {
                        events.tick(now);
                        settle(turn);
                    }
                    for &(kind, value) in &[(4, 2), (2, 1)][..delivered] {
                        lens(io, kind, value);
                    }
                    assert_eq!(io.recv(0x83), None);
                    io.limit_in(0x83, 0);
                    io.limit_in(0x82, 0);
                    io.send(1, b"macros.map 8 4 0 0\nmacros.trigger 0\n");
                    settle(turn);
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    let suspend = matches!(event, Event::Suspend);
                    let power = matches!(event, Event::PowerRemoved);
                    if power {
                        io.set_vbus(false);
                    } else {
                        io.event(event);
                    }
                    settle(turn);
                    assert!(!events.online());
                    io.limit_in(0x83, 16);
                    io.limit_in(0x82, 2);
                    if suspend {
                        io.event(Event::Resume);
                        settle(turn);
                    } else {
                        if power {
                            io.set_vbus(true);
                            settle(turn);
                            io.event(Event::Reset);
                            settle(turn);
                        }
                        crate::mount(io, &mut || settle(turn));
                    }
                    crate::release_reports(io);
                    if delivered > 0 {
                        lens(io, 4, 0);
                    }
                    if delivered == 2 {
                        lens(io, 2, 0);
                    }
                    assert_eq!(io.recv(0x83), None);
                    assert_eq!(io.recv(0x82), None);
                    for now in 10..15 {
                        macro_scan(io, events, &mut || settle(turn), now, None);
                    }
                    request(io, &mut || settle(turn), "macros.trigger 0\n");
                    macro_scan(io, events, &mut || settle(turn), 20, Some(1 << 4));
                    macro_scan(io, events, &mut || settle(turn), 21, Some(0));
                });
                let expected = if ticket > PUBLISH { &updated } else { &old };
                assert!(journal.selected() == expected.selected());
            }
        }
    }
}

fn interrupt_edits(
    initial: &Journal,
    edit: &str,
    following: Option<(&str, u32)>,
    ticket: u64,
    applied: bool,
) -> Journal {
    let mut journal = initial.clone();
    live(&mut journal, |io, clock, turn| {
        clock.markers.set(true);
        clock.manual.set(true);
        clock.hold.set(Some(ticket));
        request(io, &mut || settle(turn), edit);
        if let Some((second, delay)) = following {
            clock.now.set(delay);
            settle(turn);
            if delay == 1001 {
                assert_eq!(clock.pending.get(), Some(ticket));
            } else {
                assert_eq!(clock.submitted.get(), 0);
            }
            request(io, &mut || settle(turn), second);
        }
        if clock.pending.get().is_none() {
            clock.now.set(clock.now.get() + 1001);
        }
        settle(turn);
        assert_eq!(clock.pending.get(), Some(ticket));
        if applied {
            clock.apply.set(Some(0..clock.units.get()));
            settle(turn);
        }
    });

    journal
}

#[test]
fn only_separate_saves_expose_mixed_bindings_in_either_upload_order() {
    let mut start = saved("macros.map 8 19 0 0\n");
    live(&mut start, |io, clock, turn| {
        crate::lighting::map_keys(io, &mut || settle(turn), &[53852]);
        clock.now.set(1001);
        settle(turn);
        assert!(clock.idle.get());
    });
    let keys = format!("keymap.custom {}53852\n", "0 ".repeat(15));
    let program = "macros.map 8 20 0 0\n";
    let end = replace_and_save(&replace_and_save(&start, &keys), program);
    let before = image::restore(start.selected()).unwrap();
    let after = image::restore(end.selected()).unwrap();
    for (first, second, keys_first) in [
        (keys.as_str(), program, true),
        (program, keys.as_str(), false),
    ] {
        let middle = replace_and_save(&start, first);
        for (initial, edit, following, final_state) in [
            (&start, first, None, &middle),
            (&middle, second, None, &end),
            (&start, first, Some((second, 0)), &end),
            (&start, first, Some((second, 1000)), &end),
            (&start, first, Some((second, 1001)), &middle),
        ] {
            for ticket in 1..=2 * PUBLISH {
                for applied in [false, true] {
                    let mut journal = interrupt_edits(initial, edit, following, ticket, applied);
                    let expected = if ticket - 1 + u64::from(applied) >= PUBLISH {
                        final_state
                    } else {
                        initial
                    };
                    assert!(journal.selected() == expected.selected());
                    let mixed = journal.selected() == middle.selected();
                    assert!(!mixed || matches!(following, None | Some((_, 1001))));
                    let finalised = journal.selected() == end.selected();
                    let current = image::restore(journal.selected()).unwrap();
                    let refs = image::template::mixed_bindings(&before, &current, &after);
                    assert_eq!(refs.positions, usize::from(mixed));
                    let trigger = if finalised || (mixed && keys_first) {
                        Port::One
                    } else {
                        Port::Two
                    };
                    let key = if finalised || (mixed && !keys_first) {
                        Key::Q
                    } else {
                        Key::P
                    };
                    live_input(&mut journal, |io, events, halves, _, turn| {
                        for port in [Port::One, Port::Two] {
                            send(halves, port, 1, turn);
                            send(halves, port, 0, turn);
                            for now in 1..=5 {
                                events.tick(now + port.index() as u32 * 10);
                                settle(turn);
                            }
                            let reports = [(0, 1 << (key as u8 % 8)), (0, 0)];
                            crate::typing::reports(
                                io,
                                &mut || settle(turn),
                                if port == trigger { &reports } else { &[] },
                            );
                        }
                    });
                    assert!(!journal.recovering());
                    assert!(journal.selected() == expected.selected());
                }
            }
        }
    }
}

#[test]
fn one_bit_of_damage_after_verification_can_change_a_key_through_repair() {
    let base = saved("macros.map 8 19 0 0\n");
    let mut keys = [0; 16];
    keys[0] = Key::P as u16;
    keys[15] = 53852;
    let mut clean = base.clone();
    live(&mut clean, |io, clock, turn| {
        crate::lighting::map_keys(io, &mut || settle(turn), &keys);
        clock.now.set(1001);
        settle(turn);
    });
    for (command, affected) in [
        ("keymap.custom 18\n", Port::Two),
        ("macros.map 8 18 0 0\n", Port::One),
    ] {
        let damaged = replace_and_save(&clean, command);
        let changed: u32 = clean
            .selected()
            .iter()
            .zip(damaged.selected())
            .map(|(a, b)| (a ^ b).count_ones())
            .sum();
        assert_eq!(changed, 1);
        for staged in [true, false] {
            let mut journal = if staged {
                Journal::from_parts(*base.selected(), *damaged.selected(), [0xa5; 4]).unwrap()
            } else {
                Journal::from_parts(*damaged.selected(), *clean.selected(), [0xff; 4]).unwrap()
            };
            assert_eq!(journal.recovering(), staged);
            for _ in 0..2 {
                live_input(&mut journal, |io, events, halves, _, turn| {
                    assert_eq!(
                        request(io, &mut || settle(turn), "settings.crc\n"),
                        b"7418/7418"
                    );
                    for port in [Port::One, Port::Two] {
                        send(halves, port, 1, turn);
                        send(halves, port, 0, turn);
                        for now in 1..=5 {
                            events.tick(now + port.index() as u32 * 10);
                            settle(turn);
                        }
                        let key = if port == affected { Key::O } else { Key::P };
                        crate::typing::reports(
                            io,
                            &mut || settle(turn),
                            &[(0, 1 << (key as u8 % 8)), (0, 0)],
                        );
                    }
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == damaged.selected());
            }
        }
    }
}
