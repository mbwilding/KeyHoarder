use super::*;

const CHANNEL: usize = 1893;
const SECOND_PEER: usize = 1661 + 40;
const BRIGHTNESS: usize = 1896;
const PUBLISH: u64 = REQUESTS_PER_COPY + 1;
const SAVE: u64 = 2 * PUBLISH;
const CONNECTION: Metadata = Metadata {
    connection: true,
    name: false,
};
const NAME: Metadata = Metadata {
    connection: false,
    name: true,
};

fn cycle(clock: &Clock, turn: &mut dyn FnMut() -> bool, now: u32, triggers: Metadata) -> Metadata {
    clock.now.set(now);
    clock.metadata.set(Some(triggers));
    settle(turn);
    clock.due.get()
}

#[test]
fn interrupted_channel_and_delayed_metadata_saves_select_only_published_records() {
    let mut initial = *Journal::factory().selected();
    ble::replay(&mut initial).unwrap();
    ble::reconcile(&mut initial, &[11, 12]);
    let mut switched = initial;
    switched[CHANNEL] = 1;
    let none = Metadata::default();
    for peer in [11u8, 12] {
        let mut name = [0; 32];
        assert!(ble::cache_name(
            &mut name,
            b"old-hostold-hostold-hostold-host"
        ));
        assert!(ble::cache_name(&mut name, b"new"));
        let mut updated = switched;
        updated[SECOND_PEER] = peer;
        updated[SECOND_PEER + 2..SECOND_PEER + 8].fill(peer);
        updated[SECOND_PEER + 8..SECOND_PEER + 40].copy_from_slice(&name);
        updated[BRIGHTNESS] = 77;
        for ticket in 1..=2 * SAVE {
            for applied in [false, true] {
                let mut journal = Journal::new(initial).unwrap();
                live(&mut journal, |io, clock, turn| {
                    clock.manual.set(true);
                    clock.markers.set(true);
                    clock.hold.set(Some(ticket));
                    assert_eq!(cycle(clock, turn, 0, CONNECTION), none);
                    clock.now.set(200);
                    clock.edit.set(Some(Edit::Channel(1)));
                    clock.flush.set(true);
                    settle(turn);
                    if ticket > SAVE {
                        assert_eq!(clock.submitted.get(), SAVE);
                        assert!(clock.idle.get());
                        assert_eq!(cycle(clock, turn, 1000, NAME), none);
                        assert_eq!(cycle(clock, turn, 2001, none), CONNECTION);
                        clock.edit.set(Some(Edit::Connection {
                            id: peer.into(),
                            address: [peer; 6],
                        }));
                        io.limit_in(0x82, 0);
                        io.send(1, b"led.brightness 77\nled.brightness 99\n");
                        settle(turn);
                        assert_eq!(cycle(clock, turn, 3001, none), NAME);
                        clock
                            .edit
                            .set(Some(Edit::Name(b"new-hostold-hostold-hostold-host")));
                        settle(turn);
                        assert_eq!(cycle(clock, turn, 4001, none), none);
                        assert_eq!(clock.delay.get(), Some(1));
                        assert_eq!(cycle(clock, turn, 4002, none), none);
                        assert_eq!(io.recv(0x82), None);
                    }
                    assert_eq!(clock.pending.get(), Some(ticket));
                    if applied {
                        clock.apply.set(Some(0..clock.units.get()));
                        settle(turn);
                    }
                    assert!(clock.fault.get().is_none());
                });
                let done = ticket - 1 + u64::from(applied);
                let expected = if done < PUBLISH {
                    &initial
                } else if done < SAVE + PUBLISH {
                    &switched
                } else {
                    &updated
                };
                assert!(
                    journal.selected() == expected,
                    "ticket {ticket} applied {applied}"
                );
                live(&mut journal, |io, clock, turn| {
                    assert_eq!(
                        request(io, &mut || settle(turn), "led.brightness\n"),
                        if expected[BRIGHTNESS] == 77 {
                            &b"77 "[..]
                        } else {
                            &b"255 "[..]
                        }
                    );
                    assert_eq!(cycle(clock, turn, 8000, none), none);
                    assert!(clock.idle.get());
                });
                assert!(!journal.recovering());
                assert!(journal.selected() == expected);
            }
        }
    }
}
