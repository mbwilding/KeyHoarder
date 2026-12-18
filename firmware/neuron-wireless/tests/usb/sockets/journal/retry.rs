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
