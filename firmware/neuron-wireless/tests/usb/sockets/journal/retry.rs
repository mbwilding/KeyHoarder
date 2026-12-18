use super::*;

const REQUESTS: u64 = 2 * (REQUESTS_PER_COPY + 1);

fn upload(io: &Io, turn: &mut dyn FnMut() -> bool, backup: &[(&str, &str)]) {
    for (name, data) in backup {
        request(io, &mut || settle(turn), &format!("{name} {data}\n"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Callback {
    BeforeDeadline,
    TimeoutPartial,
    TimeoutApplied,
}

pub(super) fn during_save(backup: &[(&str, &str)], expected: &Journal) {
    for callback in [
        Callback::BeforeDeadline,
        Callback::TimeoutPartial,
        Callback::TimeoutApplied,
    ] {
        for disconnect in [false, true] {
            for ticket in 1..=REQUESTS {
                retry(backup, expected, callback, disconnect, ticket);
            }
        }
    }
}

fn retry(
    backup: &[(&str, &str)],
    expected: &Journal,
    callback: Callback,
    disconnect: bool,
    ticket: u64,
) {
    let ((name, data), prefix) = backup.split_last().unwrap();
    let last = format!("{name} {data}\n");
    let mut journal = Journal::factory();
    live(&mut journal, |io, clock, turn| {
        clock.manual.set(true);
        clock.markers.set(true);
        clock.hold.set(Some(ticket));
        upload(io, turn, prefix);
        io.limit_in(0x82, 0);
        for chunk in last.as_bytes().chunks(64) {
            io.send(1, chunk);
            settle(turn);
        }
        clock.now.set(1001);
        settle(turn);
        assert_eq!(clock.pending.get(), Some(ticket));
        assert_eq!(io.recv(0x82), None);
        let units = clock.units.get();
        clock.apply.set(Some(0..units / 2));
        settle(turn);
        if disconnect {
            io.set_vbus(false);
            settle(turn);
            io.set_vbus(true);
            settle(turn);
        }
        io.event(Event::Reset);
        settle(turn);
        io.limit_in(0x82, usize::MAX);
        address_and_configure(io, &mut || settle(turn));
        assert_eq!(io.recv(0x82), None);
        clock.now.set(1100);
        upload(io, turn, backup);
        request(io, &mut || settle(turn), "led.mode 0\n");
        assert_eq!(clock.pending.get(), Some(ticket));
        clock.now.set(1500);
        if callback != Callback::TimeoutPartial {
            clock.apply.set(Some(units / 2..units));
        }
        settle(turn);
        assert_eq!(clock.delay.get(), Some(1));
        if callback != Callback::BeforeDeadline {
            clock.now.set(1501);
            if disconnect {
                settle(turn);
                assert_eq!(clock.fault.get(), Some(Failure::Timeout));
            }
            clock.completed.set(Some(Completion::Success));
            settle(turn);
            assert_eq!(clock.accepted.get(), Some(false));
            assert_eq!(clock.fault.get(), Some(Failure::Timeout));
            clock.now.set(2101);
            settle(turn);
            assert_eq!(clock.submitted.get(), ticket);
            crate::check_backup(io, &mut || settle(turn), backup, false);
            acknowledged(io, clock, turn);
            assert_eq!(clock.fault.get(), Some(Failure::Timeout));
            assert_eq!(clock.submitted.get(), ticket);
            assert!(!clock.ready.get());
            return;
        }
        clock.completed.set(Some(Completion::Success));
        settle(turn);
        assert_eq!(clock.accepted.get(), Some(true));
        assert_eq!(clock.submitted.get(), REQUESTS);
        assert!(!clock.recovering.get());
        clock.now.set(2100);
        settle(turn);
        assert_eq!(clock.delay.get(), Some(1));
        clock.now.set(2101);
        settle(turn);
        assert_eq!(clock.fault.get(), None);
        assert!(clock.idle.get());
        assert_eq!(clock.submitted.get(), REQUESTS);
        crate::check_backup(io, &mut || settle(turn), backup, false);
    });
    if callback != Callback::BeforeDeadline {
        let publish = REQUESTS_PER_COPY + 1;
        let published =
            ticket > publish || (ticket == publish && callback == Callback::TimeoutApplied);
        let initial = Journal::factory();
        let selected = if published { expected } else { &initial };
        assert!(
            journal.selected() == selected.selected(),
            "selection at {ticket} for {callback:?}"
        );
        restore(&mut journal, backup);
    }
    assert!(
        journal.selected() == expected.selected(),
        "retry at {ticket}, disconnect {disconnect}"
    );
    live(&mut journal, |io, _, turn| {
        crate::check_backup(io, &mut || settle(turn), backup, true);
    });
}

pub(super) fn profile(alternate: bool) -> [(&'static str, String); 8] {
    let (key, brightness, layer, colours, palette) = if alternate {
        (7, "82", "2", "4 3 2 1 ", "40 30 20 10 ")
    } else {
        (4, "41", "3", "1 2 3 4 ", "10 20 30 40 ")
    };
    [
        ("led.brightness", brightness.into()),
        ("macros.map", format!("6 {key} {}", "0 ".repeat(2046))),
        (
            "superkeys.map",
            format!("{key} 224 1 1 1 1 {}", "65535 ".repeat(768)),
        ),
        (
            "keymap.custom",
            format!("53980 {key} {}", "65535 ".repeat(798)),
        ),
        (
            "combos.map",
            format!("32 {}", format!("1 2 0 0 0 0 0 0 {key} ").repeat(32)),
        ),
        ("palette", palette.repeat(16)),
        ("settings.defaultLayer", layer.into()),
        ("colormap.map", colours.repeat(445)),
    ]
}

#[test]
fn full_retry_after_a_truncated_setter_or_blocked_acknowledgement() {
    let values = profile(false);
    interrupted_restores(&values.each_ref().map(|(name, data)| (*name, data.trim())));
}

#[test]
fn replacement_profile_waits_for_its_own_publication() {
    let values = [profile(false), profile(true)];
    let profiles = values
        .each_ref()
        .map(|items| items.each_ref().map(|(name, data)| (*name, data.trim())));
    let expected = profiles.each_ref().map(|backup| {
        let mut journal = Journal::factory();
        restore(&mut journal, backup);
        *journal.selected()
    });
    assert!(expected[0] != expected[1]);
    let publish = REQUESTS + REQUESTS_PER_COPY + 1;
    for first in 0..2 {
        for ticket in 1..=REQUESTS {
            for applied in [false, true] {
                let mut journal = Journal::factory();
                live(&mut journal, |io, clock, turn| {
                    clock.manual.set(true);
                    clock.markers.set(true);
                    clock.hold.set(Some(ticket));
                    upload(io, turn, &profiles[first]);
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    let units = clock.units.get();
                    clock.apply.set(Some(0..units / 2));
                    clock.now.set(1100);
                    upload(io, turn, &profiles[1 - first]);
                    crate::check_backup(io, &mut || settle(turn), &profiles[1 - first], false);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    clock.hold.set(Some(publish));
                    clock.now.set(1500);
                    clock.apply.set(Some(units / 2..units));
                    clock.completed.set(Some(Completion::Success));
                    settle(turn);
                    assert_eq!(clock.submitted.get(), REQUESTS);
                    assert_eq!(clock.delay.get(), Some(601));
                    clock.now.set(2101);
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(publish));
                    if applied {
                        clock.apply.set(Some(0..1));
                        settle(turn);
                    }
                    assert_eq!(clock.fault.get(), None);
                });
                let choice = if applied { 1 - first } else { first };
                assert!(
                    journal.selected() == &expected[choice],
                    "ticket {ticket}, applied {applied}"
                );
                live(&mut journal, |io, _, turn| {
                    crate::check_backup(io, &mut || settle(turn), &profiles[choice], true);
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == &expected[choice]);
            }
        }
    }
}
