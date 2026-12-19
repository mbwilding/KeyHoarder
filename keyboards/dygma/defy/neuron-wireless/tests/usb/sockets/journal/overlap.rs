use super::*;

const HOLD: usize = 4458;
const OVERLAP: usize = 4471;
const COPY: u64 = REQUESTS_PER_COPY;
const SAVE: u64 = 2 * COPY;
const MINIMUM: &str = "qukeys.minimumHoldTime 500\n";
const CORRECTION: &str = "superkeys.overlap 27\n";

fn read(io: &Io, turn: &mut dyn FnMut() -> bool, hold: u8, overlap: u8) {
    for (name, value) in [
        ("qukeys.minimumHoldTime", hold),
        ("superkeys.overlap", overlap),
    ] {
        assert_eq!(
            request(io, &mut || settle(turn), &format!("{name}\n")),
            format!("{value} ").as_bytes()
        );
    }
}

#[test]
fn interrupted_separate_saves_keep_a_complete_pair_in_both_command_orders() {
    for minimum_first in [true, false] {
        let (first, second, interim, final_pair) = if minimum_first {
            (MINIMUM, CORRECTION, [244, 244], [244, 27])
        } else {
            (CORRECTION, MINIMUM, [50, 27], [244, 244])
        };
        for cut in 1..=2 * SAVE {
            let mut journal = Journal::factory();
            let mut expected = *journal.selected();
            live(&mut journal, |io, clock, turn| {
                clock.hold.set(Some(cut));
                request(io, &mut || settle(turn), first);
                clock.now.set(1001);
                settle(turn);
                clock.now.set(1100);
                io.limit_in(0x82, 0);
                io.send(1, format!("{second}superkeys.overlap 99\n").as_bytes());
                settle(turn);
                assert_eq!(io.recv(0x82), None);
                if cut > SAVE {
                    clock.now.set(2101);
                    settle(turn);
                }
                assert_eq!(clock.pending.get(), Some(cut));
                assert_eq!(clock.fault.get(), None);
                assert_eq!(io.recv(0x82), None);
            });
            let [hold, overlap] = if cut <= COPY {
                [50, 80]
            } else if cut <= SAVE + COPY {
                interim
            } else {
                final_pair
            };
            expected[HOLD] = hold;
            expected[OVERLAP] = overlap;
            assert!(
                *journal.selected() == expected,
                "before restart {minimum_first} {cut}"
            );
            live(&mut journal, |io, clock, turn| {
                read(io, turn, hold, overlap);
                assert!(!clock.recovering.get());
                clock.now.set(9000);
                settle(turn);
                assert!(clock.idle.get());
            });
            assert!(
                *journal.selected() == expected,
                "after restart {minimum_first} {cut}"
            );
        }
    }
}

#[test]
fn bus_reset_while_the_first_acknowledgement_is_blocked_discards_the_correction() {
    for blocked in [false, true] {
        let mut journal = Journal::factory();
        live(&mut journal, |io, clock, turn| {
            io.limit_in(0x82, usize::from(!blocked));
            io.send(1, format!("{MINIMUM}{CORRECTION}").as_bytes());
            settle(turn);
            io.event(Event::Reset);
            settle(turn);
            io.limit_in(0x82, 4);
            address_and_configure(io, &mut || settle(turn));
            read(io, turn, 244, if blocked { 244 } else { 27 });
            clock.now.set(1001);
            settle(turn);
            assert_eq!(clock.submitted.get(), SAVE);
        });
        live(&mut journal, |io, _, turn| {
            read(io, turn, 244, if blocked { 244 } else { 27 })
        });
    }
}
