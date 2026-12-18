use super::*;
use crate::macro_scan;

const PUBLISH: u64 = REQUESTS_PER_COPY + 1;
const OLD: &str = "macros.map 8 4 0 6 5 2 0 10 7 5 0 0\n";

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
                live_input(&mut journal, |io, events, clock, turn| {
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
                    macro_scan(io, events, &mut || settle(turn), 20, Some(0));
                    macro_scan(io, events, &mut || settle(turn), 21, None);
                    assert_eq!(io.recv(0x82), None);
                    assert!(clock.fault.get().is_none());
                });
                let published = ticket - 1 + u64::from(applied) >= PUBLISH;
                let expected = if published { &updated } else { &original };
                assert!(journal.selected() == expected.selected());
                live_input(&mut journal, |io, events, _, turn| {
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
