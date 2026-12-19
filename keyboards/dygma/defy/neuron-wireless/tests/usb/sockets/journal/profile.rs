mod serial;
mod volume;
use super::*;
use focus_protocol::{Focus, image};

#[path = "../../../../../../../../qemu/connection-guest/src/tables/fixture.rs"]
mod fixture;

fn readback(io: &Io, turn: &mut dyn FnMut() -> bool, reference: &mut Focus) {
    for name in image::backup_commands() {
        let line = format!("{name}\n");
        let bytes = line
            .bytes()
            .find_map(|b| reference.push(b).map(<[u8]>::to_vec))
            .unwrap();
        let expected = bytes.strip_suffix(b"\r\n.\r\n").unwrap();
        assert!(
            request(io, &mut || settle(turn), &line) == expected,
            "{name}"
        );
    }
}

fn replay(lines: &[String], start: u32, wait: u32) -> Journal {
    let mut initial = *Journal::factory().selected();
    initial[0] = 128;
    replay_over(initial, lines, start, wait)
}

fn replay_over(initial: [u8; image::SIZE], lines: &[String], start: u32, wait: u32) -> Journal {
    let mut journal = Journal::new(initial).unwrap();
    let mut reference = image::restore(&initial).unwrap();
    let mut store = image::eeprom::Eeprom::begin(initial);
    let mut due = None;
    live(&mut journal, |io, clock, turn| {
        clock.markers.set(true);
        clock.now.set(start);
        for (step, line) in lines.iter().enumerate() {
            let now = start.wrapping_add(step as u32);
            clock.now.set(now);
            assert!(
                request(io, &mut || settle(turn), line).is_empty(),
                "step {step}"
            );
            for b in line.bytes() {
                reference.push(b);
            }
            if store.capture(&mut reference, now).unwrap() {
                due = Some(now);
            }
        }
        assert_eq!(clock.submitted.get(), 0);
        let last = due.unwrap_or(start);
        clock.now.set(last.wrapping_add(wait));
        settle(turn);
        let saved = due.is_some() && wait > 1000 && store.buffer() != &initial;
        assert_eq!(
            clock.submitted.get(),
            if saved {
                2 * (REQUESTS_PER_COPY + 1)
            } else {
                0
            }
        );
        if wait > 1000 {
            readback(io, turn, &mut reference);
        }
    });
    let selected = if wait > 1000 {
        store.buffer()
    } else {
        &initial
    };
    assert!(
        journal.selected() == selected,
        "prefix {} after {wait} ms",
        lines.len()
    );
    if wait > 1000 {
        let mut cold = image::restore(selected).unwrap();
        live(&mut journal, |io, clock, turn| {
            readback(io, turn, &mut cold);
            assert_eq!(clock.submitted.get(), 0);
        });
    }
    journal
}

fn profile() -> Vec<String> {
    let mut args = [0; 8192];
    let lines: Vec<_> = image::backup_commands()
        .map(|name| {
            let len = fixture::input(name, &mut args);
            format!("{name} {}\n", std::str::from_utf8(&args[..len]).unwrap())
        })
        .collect();
    assert_eq!(lines.len(), 43);
    lines
}

fn continue_restore(mut journal: Journal, lines: &[String]) -> (Journal, Vec<u8>) {
    let mut hop = Vec::new();
    live(&mut journal, |io, clock, turn| {
        clock.markers.set(true);
        for line in lines {
            assert!(request(io, &mut || settle(turn), line).is_empty());
        }
        hop = request(io, &mut || settle(turn), "wireless.rf.channelHop\n");
        clock.now.set(1001);
        settle(turn);
        assert!(clock.idle.get());
    });
    (journal, hop)
}

#[test]
fn resume_after_acknowledgement_or_replay_the_entire_profile() {
    let mut lines = profile();
    for reverse in [false, true] {
        let start = if reverse { u32::MAX - 20 } else { 0 };
        let expected = replay(&lines, start, 1001);
        for end in 1..=lines.len() {
            for wait in [1000, 1001] {
                let prefix = replay(&lines[..end], start, wait);
                let (full, hop) = continue_restore(prefix.clone(), &lines);
                assert!(
                    full.selected() == expected.selected(),
                    "full at {end}, {wait}, {reverse}"
                );
                assert_eq!(hop, b"37 ");
                let remaining = &lines[end..];
                let (resumed, hop) = continue_restore(prefix, remaining);
                let sent_hop = remaining
                    .iter()
                    .any(|line| line.starts_with("wireless.rf.channelHop "));
                assert_eq!(hop, if sent_hop { &b"37 "[..] } else { b"0 " });
                let only_volatile = end == 1 && lines[0].starts_with("wireless.rf.channelHop ");
                let durable = wait > 1000 || only_volatile;
                assert_eq!(
                    resumed.selected() == expected.selected(),
                    durable,
                    "resume at {end}, {wait}, {reverse}"
                );
            }
        }
        lines.reverse();
    }
}

#[test]
fn complete_live_readback_cannot_confirm_publication() {
    const PUBLISH: u64 = REQUESTS_PER_COPY + 1;
    let mut lines = profile();
    let mut initial = *Journal::factory().selected();
    initial[0] = 128;
    for start in [0u32, u32::MAX - 500] {
        let expected = replay(&lines, start, 1001);
        assert!(expected.selected() != &initial);
        let mut reference = image::restore(&initial).unwrap();
        for line in &lines {
            for b in line.bytes() {
                reference.push(b);
            }
        }
        for ticket in 1..=2 * PUBLISH {
            for applied in [false, true] {
                let mut journal = Journal::new(initial).unwrap();
                live(&mut journal, |io, clock, turn| {
                    clock.manual.set(true);
                    clock.markers.set(true);
                    clock.hold.set(Some(ticket));
                    clock.now.set(start);
                    for line in &lines {
                        assert!(request(io, &mut || settle(turn), line).is_empty());
                    }
                    clock.now.set(start.wrapping_add(1000));
                    settle(turn);
                    assert_eq!(clock.submitted.get(), 0);
                    if ticket == 1 {
                        readback(io, turn, &mut reference);
                        assert_eq!(clock.submitted.get(), 0);
                    }
                    clock.now.set(start.wrapping_add(1001));
                    settle(turn);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    if applied {
                        clock.apply.set(Some(0..clock.units.get()));
                        settle(turn);
                    }
                    readback(io, turn, &mut reference);
                    assert_eq!(clock.pending.get(), Some(ticket));
                    assert_eq!(clock.fault.get(), None);
                    clock.now.set(start.wrapping_add(1501));
                    settle(turn);
                    assert_eq!(clock.fault.get(), Some(Failure::Timeout));
                    readback(io, turn, &mut reference);
                    assert_eq!(clock.submitted.get(), ticket);
                    assert!(!clock.ready.get());
                });
                let published = ticket > PUBLISH || ticket == PUBLISH && applied;
                let selected = if published {
                    expected.selected()
                } else {
                    &initial
                };
                assert!(journal.selected() == selected);
                let mut cold = image::restore(selected).unwrap();
                live(&mut journal, |io, _, turn| readback(io, turn, &mut cold));
                assert!(!journal.recovering());
                assert!(journal.selected() == selected);
            }
        }
        lines.reverse();
    }
}

fn aligned_restore(line: &str, split: usize, start: u32, delay: u32, blocked: bool) {
    let mut journal = Journal::factory();
    let mut expected = *journal.selected();
    let mut reference = image::restore(&expected).unwrap();
    for b in line.bytes() {
        reference.push(b);
    }
    image::save(&mut reference, &mut expected).unwrap();
    live(&mut journal, |io, clock, turn| {
        clock.markers.set(true);
        clock.now.set(start);
        for chunk in line.as_bytes()[..split].chunks(64) {
            assert_eq!(chunk.len(), 64);
            io.send(1, chunk);
            settle(turn);
        }
        let now = start.wrapping_add(delay);
        clock.now.set(now);
        settle(turn);
        assert_eq!(io.recv(0x82), None);
        assert_eq!(clock.submitted.get(), 0);
        if blocked {
            io.limit_in(0x82, 0);
        }
        io.send(1, &line.as_bytes()[split..]);
        settle(turn);
        clock.now.set(now.wrapping_add(1000));
        settle(turn);
        assert_eq!(clock.submitted.get(), 0);
        clock.now.set(now.wrapping_add(1001));
        settle(turn);
        assert_eq!(clock.submitted.get(), 2 * (REQUESTS_PER_COPY + 1));
        if blocked {
            assert_eq!(io.recv(0x82), None);
            io.limit_in(0x82, usize::MAX);
            settle(turn);
        }
        let reply: Vec<_> = std::iter::from_fn(|| io.recv(0x82)).flatten().collect();
        assert_eq!(reply, b"\r\n.\r\n7418/7418\r\n.\r\n");
    });
    assert!(journal.selected() == &expected);
}

#[test]
fn stalled_table_packets_keep_the_next_query_and_save_while_replies_are_blocked() {
    let mut buffer = [0; 320];
    let mut cases = 0;
    for name in ["macros.map", "keymap.custom"] {
        for packets in 1..=4 {
            for digits in 0..=3 {
                let (data, split) = fixture::aligned(name, packets, digits, &mut buffer);
                let line = format!("{name} {data}\nsettings.crc\n");
                let at = name.len() + 1 + split;
                assert_eq!(at, packets * 64);
                for start in [0, u32::MAX - 500] {
                    for delay in [0, 999, 1000, 1001] {
                        for blocked in [false, true] {
                            aligned_restore(&line, at, start, delay, blocked);
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 512);
}

#[test]
#[ignore = "cargo xtask connection --template generates the pinned public data"]
fn bundled_wireless_template_after_each_acknowledgement() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../target/connection/public-template.txt");
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines: Vec<_> = text.split_inclusive('\n').map(String::from).collect();
    assert_eq!(lines.len(), 30);
    lines.push("led.mode 0\n".into());
    let mut prior = profile();
    prior.reverse();
    let previous = replay(&prior, u32::MAX - 20, 1001);
    let factory = *Journal::factory().selected();
    let mut custom_only = factory;
    custom_only[0] = 128;
    check_thumb_resumes(factory, &lines);
    let original = check_cached_retries(factory, &lines);
    let custom = check_cached_retries(custom_only, &lines);
    assert_eq!(original.len(), 17);
    assert_eq!(custom.len(), 16);
    assert_eq!(
        original.difference(&custom).copied().collect::<Vec<_>>(),
        ["keymap.onlyCustom"]
    );
    for initial in [factory, custom_only, *previous.selected()] {
        let expected = replay_over(initial, &lines, 0, 1001);
        super::super::lighting_wired::template::check(expected.selected(), &text);
        for end in 1..=lines.len() {
            for wait in [1000, 1001] {
                let partial = replay_over(initial, &lines[..end], u32::MAX - 15, wait);
                let (retried, _) = continue_restore(partial, &lines);
                assert!(
                    retried.selected() == expected.selected(),
                    "prefix {end}, wait {wait}"
                );
            }
        }
    }
}

fn binding_readback(journal: &mut Journal) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut values = Default::default();
    live(journal, |io, _, turn| {
        let mut read = |line| request(io, &mut || settle(turn), line);
        values = (
            read("settings.crc\n"),
            read("keymap.custom\n"),
            read("macros.map\n"),
        );
    });
    values
}

fn check_thumb_resumes(factory: [u8; image::SIZE], lines: &[String]) {
    let seeded = replay(
        &[
            "superkeys.map 4 7 1 1 1 1\n".into(),
            "macros.map 8 23 0 0\n".into(),
        ],
        0,
        1001,
    );
    for (initial, prior_key) in [
        (factory, None),
        (*seeded.selected(), Some(hid_reports::Key::T)),
    ] {
        let before = image::restore(&initial).unwrap();
        let end = replay_over(initial, lines, 0, 1001);
        let after = image::restore(end.selected()).unwrap();
        let mut complete = end.clone();
        let (crc, keys, macros) = binding_readback(&mut complete);
        let mut hazards = 0;
        for stop in 0..=30 {
            let partial = if stop == 0 {
                Journal::new(initial).unwrap()
            } else {
                replay_over(initial, &lines[..stop], 0, 1001)
            };
            let focus = image::restore(partial.selected()).unwrap();
            let mixed = image::template::mixed_bindings(&before, &focus, &after);
            let exposed = (2..20).contains(&stop);
            assert_eq!(mixed.positions, usize::from(exposed), "stop {stop}");
            let built_in = stop == 2 && prior_key.is_none();
            let thumb = if built_in {
                Some(hid_reports::Key::End)
            } else {
                prior_key
            };
            if exposed {
                super::super::lighting_wired::template::partial_thumb(partial.selected(), thumb);
            }
            for ack in stop.max(1)..=30 {
                let (mut resumed, _) = continue_restore(partial.clone(), &lines[ack..]);
                let cold = image::restore(resumed.selected()).unwrap();
                let stale = exposed && ack >= 20;
                let mixed = image::template::mixed_bindings(&before, &cold, &after);
                let skipped_role = stop == 0 && ack == 1;
                assert_eq!(
                    mixed.actions,
                    usize::from(skipped_role),
                    "saved {stop}, acknowledged {ack}"
                );
                if skipped_role {
                    super::super::lighting_wired::template::stale_left_thumb(
                        resumed.selected(),
                        prior_key.is_some(),
                    );
                }
                assert_eq!(
                    mixed.positions,
                    usize::from(stale),
                    "saved {stop}, acknowledged {ack}"
                );
                if stale || (built_in && ack >= 3) {
                    hazards += usize::from(stale);
                    let (layout, binding, programs) = binding_readback(&mut resumed);
                    assert_eq!(layout, crc);
                    assert!(binding == keys);
                    assert_eq!(programs != macros, stale);
                    live(&mut resumed, |io, _, turn| {
                        assert_eq!(
                            request(io, &mut || settle(turn), "keymap.onlyCustom\n"),
                            if built_in { b"0 " } else { b"1 " }
                        );
                    });
                    super::super::lighting_wired::template::partial_thumb(
                        resumed.selected(),
                        thumb,
                    );
                }
                if resumed.selected() != end.selected() {
                    let (fixed, _) = continue_restore(resumed, lines);
                    assert!(
                        fixed.selected() == end.selected(),
                        "saved {stop}, acknowledged {ack}"
                    );
                }
            }
        }
        assert_eq!(hazards, 198);
    }
}

fn check_cached_retries(
    initial: [u8; image::SIZE],
    lines: &[String],
) -> std::collections::BTreeSet<&str> {
    let (finish, commands) = lines.split_last().unwrap();
    assert_eq!(finish, "led.mode 0\n");
    let expected = replay_over(initial, lines, 0, 1001);
    let mut mismatches = std::collections::BTreeSet::new();
    for lost in 0..commands.len() {
        let mut journal = Journal::new(initial).unwrap();
        let mut response_changed = false;
        live(&mut journal, |io, clock, turn| {
            let mut cache = std::collections::HashMap::new();
            for pass in 0..2 {
                let mut sent = 0;
                for (i, line) in commands.iter().enumerate() {
                    let (name, value) = line.trim().split_once(' ').unwrap();
                    if cache.insert(name, value) == Some(value) {
                        continue;
                    }
                    if i != lost || pass == 1 {
                        assert!(request(io, &mut || settle(turn), line).is_empty());
                        sent += 1;
                    }
                }
                assert_eq!(sent, if pass == 0 { commands.len() - 1 } else { 0 });
                assert!(request(io, &mut || settle(turn), finish).is_empty());
                clock.now.set(1001 * (pass + 1));
                settle(turn);
                assert!(clock.idle.get());
            }
            let name = commands[lost].split_once(' ').unwrap().0;
            let query = format!("{name}\n");
            let actual = request(io, &mut || settle(turn), &query);
            let mut reference = image::restore(expected.selected()).unwrap();
            let reply = query
                .bytes()
                .find_map(|b| reference.push(b).map(<[u8]>::to_vec))
                .unwrap();
            response_changed = actual != reply.strip_suffix(b"\r\n.\r\n").unwrap();
        });
        let changed = journal.selected() != expected.selected();
        assert_eq!(response_changed, changed, "lost command {lost}");
        if changed {
            mismatches.insert(commands[lost].split_once(' ').unwrap().0);
        }
        let (fixed, _) = continue_restore(journal, lines);
        assert!(fixed.selected() == expected.selected());
    }
    mismatches
}

#[test]
fn malformed_restore_rows_do_not_undo_an_earlier_brightness_change() {
    for name in [
        "keymap.custom",
        "macros.map",
        "superkeys.map",
        "palette",
        "colormap.map",
        "combos.map",
        "led.fade",
    ] {
        let mut journal = Journal::factory();
        let query = format!("{name}\n");
        let mut before = Vec::new();
        let mut after = Vec::new();
        live(&mut journal, |io, clock, turn| {
            let mut ask = |line: &str| request(io, &mut || settle(turn), line);
            before = ask(&query);
            assert_ne!(ask("led.brightness\n"), b"17 ");
            assert!(ask("led.brightness 17\n").is_empty());
            let argument = if name == "led.fade" {
                "[object Object]"
            } else {
                "63"
            };
            let _ = ask(&format!("{name} {argument}\n"));
            let _ = ask("led.mode 0\n");
            after = ask(&query);
            clock.now.set(1001);
            settle(turn);
            assert!(clock.idle.get());
        });
        live(&mut journal, |io, _, turn| {
            let mut ask = |line: &str| request(io, &mut || settle(turn), line);
            assert_eq!(ask("led.brightness\n"), b"17 ");
            assert!(ask(&query) == after, "{name}");
        });
        match name {
            "keymap.custom" | "macros.map" | "superkeys.map" => {
                assert!(after.starts_with(b"63 ") && after != before, "{name}")
            }
            "combos.map" => assert_eq!(
                after,
                format!("32 {}", "255 255 255 255 255 255 0 0 0 ".repeat(32)).as_bytes()
            ),
            _ => assert!(after == before, "{name}"),
        }
    }
}
