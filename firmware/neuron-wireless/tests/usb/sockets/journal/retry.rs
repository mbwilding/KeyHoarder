use super::*;

const REQUESTS: u64 = 2 * (REQUESTS_PER_COPY + 1);

fn upload(io: &Io, turn: &mut dyn FnMut() -> bool, backup: &[(&str, &str)]) {
    for (name, data) in backup {
        request(io, &mut || settle(turn), &format!("{name} {data}\n"));
    }
}

pub(super) fn during_save(backup: &[(&str, &str)], expected: &Journal) {
    let ((name, data), prefix) = backup.split_last().unwrap();
    let last = format!("{name} {data}\n");
    for disconnect in [false, true] {
        for ticket in 1..=REQUESTS {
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
                clock.apply.set(Some(units / 2..units));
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
            assert!(
                journal.selected() == expected.selected(),
                "retry at {ticket}, disconnect {disconnect}"
            );
            live(&mut journal, |io, _, turn| {
                crate::check_backup(io, &mut || settle(turn), backup, true);
            });
        }
    }
}
