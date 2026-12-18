use super::*;
use defy_core::focus::image;

fn interrupt(io: &Io, turn: &mut dyn FnMut() -> bool, event: Event) {
    match event {
        Event::Suspend => {
            io.event(Event::Suspend);
            settle(turn);
            io.event(Event::Resume);
            settle(turn);
            crate::released(io);
            return;
        }
        Event::PowerRemoved => {
            io.set_vbus(false);
            settle(turn);
            io.set_vbus(true);
            settle(turn);
        }
        Event::Reset => (),
        _ => unreachable!(),
    }
    io.event(Event::Reset);
    settle(turn);
    address_and_configure(io, &mut || settle(turn));
}

#[test]
fn all_backup_queries_wait_for_the_newline_across_every_name_split() {
    let mut journal = Journal::factory();
    let original = *journal.selected();
    let mut reference = image::restore(&original).unwrap();
    live(&mut journal, |io, clock, turn| {
        let mut cuts = 0;
        for name in image::backup_commands() {
            let line = format!("{name}\n");
            let expected = line
                .bytes()
                .find_map(|b| reference.push(b).map(<[u8]>::to_vec))
                .unwrap();
            let body = expected.strip_suffix(b"\r\n.\r\n").unwrap();
            for at in 1..line.len() {
                io.send(1, &line.as_bytes()[..at]);
                settle(turn);
                clock.now.set(clock.now.get().wrapping_add(1001));
                settle(turn);
                assert_eq!(io.recv(0x82), None);
                let reply = request(io, &mut || settle(turn), &line[at..]);
                assert!(reply == body, "{name} at {at}");
                cuts += 1;
            }
        }
        assert_eq!(cuts, 732);
        assert_eq!(clock.submitted.get(), 0);
    });
    assert!(journal.selected() == &original);
}

#[test]
fn reconnect_discards_each_unfinished_query_before_the_first_new_command() {
    for event in [Event::Reset, Event::PowerRemoved, Event::Suspend] {
        let mut journal = Journal::factory();
        live(&mut journal, |io, clock, turn| {
            for name in image::backup_commands() {
                for at in 1..=name.len() {
                    io.send(1, &name.as_bytes()[..at]);
                    settle(turn);
                    assert_eq!(io.recv(0x82), None);
                    interrupt(io, turn, event);
                    assert_eq!(io.recv(0x82), None);
                    assert_eq!(
                        request(io, &mut || settle(turn), "settings.crc\n"),
                        b"7418/7418",
                        "{event:?} {name} at {at}"
                    );
                }
            }
            assert_eq!(clock.submitted.get(), 0);
        });
    }
}

#[test]
fn disconnected_table_prefixes_cannot_leak_into_the_next_save() {
    let mut cuts = 0;
    let source = Journal::factory();
    let mut expected = *source.selected();
    let mut reference = image::restore(&expected).unwrap();
    for &byte in b"led.brightness 17\n" {
        reference.push(byte);
    }
    image::save(&mut reference, &mut expected).unwrap();
    for (name, data) in super::retry::profile(false) {
        let line = format!("{name} {}", data.trim());
        if line.len() <= 64 {
            continue;
        }
        for at in (64..line.len()).step_by(64).chain([line.len()]) {
            for event in [Event::Reset, Event::PowerRemoved, Event::Suspend] {
                let mut journal = source.clone();
                live(&mut journal, |io, clock, turn| {
                    let query = format!("{name}\n");
                    let before = request(io, &mut || settle(turn), &query);
                    for chunk in line.as_bytes()[..at].chunks(64) {
                        io.send(1, chunk);
                        settle(turn);
                    }
                    clock.now.set(1001);
                    settle(turn);
                    assert_eq!(io.recv(0x82), None);
                    assert_eq!(clock.submitted.get(), 0);
                    interrupt(io, turn, event);
                    assert!(
                        request(io, &mut || settle(turn), &query) == before,
                        "{name} at {at} after {event:?}"
                    );
                    request(io, &mut || settle(turn), "led.brightness 17\n");
                    clock.now.set(2002);
                    settle(turn);
                    assert_eq!(clock.submitted.get(), 2 * REQUESTS_PER_COPY);
                    assert!(clock.idle.get());
                });
                assert!(
                    journal.selected() == &expected,
                    "{name} at {at} after {event:?}"
                );
                cuts += 1;
            }
        }
    }
    assert_eq!(cuts, 852);
}

#[test]
fn decimal_pauses_do_not_join_an_earlier_save_or_extend_its_deadline() {
    let mut cases = 0;
    let mut seed = *Journal::factory().selected();
    let mut setup = image::restore(&seed).unwrap();
    for b in b"macros.map 11 11 11 11 11 0 0\n" {
        setup.push(*b);
    }
    image::save(&mut setup, &mut seed).unwrap();
    let initial = Journal::new(seed).unwrap();
    let earlier = "led.brightness 17\n";
    let mut first = *initial.selected();
    let mut reference = image::restore(&first).unwrap();
    for b in earlier.bytes() {
        reference.push(b);
    }
    image::save(&mut reference, &mut first).unwrap();
    for (name, digits) in [
        ("mouse.speed", "253"),
        ("qukeys.minimumHoldTime", "149"),
        ("superkeys.timeout", "54321"),
        ("superkeys.holdstart", "21234"),
        ("mouse.speedDelay", "253 149"),
        ("mouse.accelDelay", "253 149"),
        ("mouse.wheelDelay", "253 149"),
        ("qukeys.holdTimeout", "253 149"),
        ("macros.map", "8 123 0 0"),
        ("keymap.custom", "4 260 5 6"),
    ] {
        let line = format!("{name} {digits}\n");

        let mut expected = *initial.selected();
        let mut reference = image::restore(&expected).unwrap();
        for b in earlier.bytes().chain(line.bytes()) {
            reference.push(b);
        }
        image::save(&mut reference, &mut expected).unwrap();
        for start in [0u32, u32::MAX - 500] {
            for delay in [0, 999, 1000, 1001] {
                for split in 0..=digits.len() {
                    let at = name.len() + 1 + split;
                    let now = start.wrapping_add(delay);
                    for cut in [true, false] {
                        let mut journal = initial.clone();
                        live(&mut journal, |io, clock, turn| {
                            let save = 2 * (REQUESTS_PER_COPY + 1);
                            clock.markers.set(true);
                            clock.now.set(start);
                            request(io, &mut || settle(turn), earlier);
                            io.send(1, &line.as_bytes()[..at]);
                            settle(turn);
                            clock.now.set(now);
                            settle(turn);
                            assert_eq!(io.recv(0x82), None);
                            let prior = if delay == 1001 { save } else { 0 };
                            assert_eq!(clock.submitted.get(), prior);
                            if prior == 0 {
                                assert_eq!(clock.delay.get(), Some(1001 - delay));
                            }
                            if cut {
                                return;
                            }
                            assert!(request(io, &mut || settle(turn), &line[at..]).is_empty());
                            assert_eq!(clock.delay.get(), Some(1001));
                            clock.now.set(now.wrapping_add(1000));
                            settle(turn);
                            assert_eq!(clock.submitted.get(), prior);
                            clock.now.set(now.wrapping_add(1001));
                            settle(turn);
                            assert_eq!(clock.submitted.get(), prior + save);
                            assert!(clock.idle.get());
                        });
                        let saved = match (cut, delay) {
                            (true, 1001) => &first,
                            (true, _) => initial.selected(),
                            (false, _) => &expected,
                        };
                        assert!(
                            journal.selected() == saved,
                            "{name} at {split} after {delay} ms, cut {cut}"
                        );
                    }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 576);
}

#[test]
fn blocked_mode_changes_remain_volatile_during_every_pending_save_request() {
    let initial = Journal::factory();
    let mut expected = *initial.selected();
    let mut reference = image::restore(&expected).unwrap();
    for b in b"led.brightness 42\n" {
        reference.push(*b);
    }
    image::save(&mut reference, &mut expected).unwrap();
    let requests = 2 * (REQUESTS_PER_COPY + 1);
    for event in [Event::Reset, Event::Suspend, Event::PowerRemoved] {
        for ticket in 1..=requests {
            let mut journal = initial.clone();
            live(&mut journal, |io, clock, turn| {
                clock.markers.set(true);
                clock.manual.set(true);
                clock.hold.set(Some(ticket));
                request(io, &mut || settle(turn), "led.brightness 42\n");
                clock.now.set(1001);
                settle(turn);
                assert_eq!(clock.pending.get(), Some(ticket));
                io.limit_in(0x82, 0);
                io.send(1, b"led.mode 257\nled.mode 0\n");
                settle(turn);
                assert_eq!(io.recv(0x82), None);
                clock.now.set(1500);
                interrupt(io, turn, event);
                io.limit_in(0x82, usize::MAX);
                assert_eq!(clock.delay.get(), Some(1));
                assert_eq!(request(io, &mut || settle(turn), "led.mode\n"), b"1 ");
                clock.apply.set(Some(0..clock.units.get()));
                clock.completed.set(Some(Completion::Success));
                settle(turn);
                assert_eq!(clock.accepted.get(), Some(true));
                clock.now.set(2501);
                settle(turn);
                assert_eq!(clock.submitted.get(), requests);
                assert!(clock.idle.get());
            });
            assert!(journal.selected() == &expected);
            live(&mut journal, |io, clock, turn| {
                assert_eq!(request(io, &mut || settle(turn), "led.mode\n"), b"0 ");
                assert_eq!(
                    request(io, &mut || settle(turn), "led.brightness\n"),
                    b"42 "
                );
                assert_eq!(clock.submitted.get(), 0);
            });
        }
    }
}
