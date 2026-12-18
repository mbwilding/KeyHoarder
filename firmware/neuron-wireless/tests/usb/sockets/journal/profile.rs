use super::*;
use defy_core::focus::{Focus, image};

#[path = "../../../../../../tools/connection/tables/fixture.rs"]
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

fn replay(lines: &[String], start: u32, wait: u32) {
    let mut initial = *Journal::factory().selected();
    initial[0] = 128;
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
        let saved = due.is_some() && wait > 1000;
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
}

#[test]
fn every_profile_prefix_at_the_publication_deadline() {
    let mut args = [0; 8192];
    let mut lines: Vec<_> = image::backup_commands()
        .map(|name| {
            let len = fixture::input(name, &mut args);
            format!("{name} {}\n", std::str::from_utf8(&args[..len]).unwrap())
        })
        .collect();
    assert_eq!(lines.len(), 43);
    for start in [0, u32::MAX - 20] {
        for end in 1..=lines.len() {
            for wait in [1000, 1001] {
                replay(&lines[..end], start, wait);
            }
        }
        lines.reverse();
    }
}
