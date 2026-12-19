use super::super::lighting_wired::{check_cold_colours, colour};
use super::*;
use std::fmt::Write;

const PUBLISH: u64 = REQUESTS_PER_COPY + 1;
const SAVE: u64 = 2 * PUBLISH;

#[test]
fn palette_and_layer_table_survive_interrupted_grouped_and_separate_saves() {
    let initial = *Journal::factory().selected();
    let mut expected = initial;
    let mut palette = String::from("palette");
    let mut layers = String::from("colormap.map");
    for i in 0..64 {
        let v = i as u8 + 1;
        expected[3501 + i] = !v;
        write!(palette, " {v}").unwrap();
    }
    for i in 0..890 {
        let a = colour(i / 89, i % 89 * 2);
        let b = colour(i / 89, i % 89 * 2 + 1);
        expected[3565 + i] = a << 4 | b;
        write!(layers, " {a} {b}").unwrap();
    }
    palette.push('\n');
    layers.push('\n');
    for palette_first in [true, false] {
        let (first, second) = if palette_first {
            (&palette, &layers)
        } else {
            (&layers, &palette)
        };
        let mut interim = initial;
        let range = if palette_first {
            3501..3565
        } else {
            3565..4455
        };
        interim[range.clone()].copy_from_slice(&expected[range]);
        let blocked = format!("{second}led.brightness 99\n");
        for separate in [false, true] {
            let last = if separate { 2 * SAVE } else { SAVE };
            for ticket in 1..=last {
                for applied in [false, true] {
                    let mut journal = Journal::factory();
                    live(&mut journal, |io, clock, turn| {
                        clock.manual.set(true);
                        clock.markers.set(true);
                        clock.hold.set(Some(ticket));
                        request(io, &mut || settle(turn), first);
                        clock.now.set(if separate { 1001 } else { 1000 });
                        settle(turn);
                        io.limit_in(0x82, 0);
                        for packet in blocked.as_bytes().chunks(64) {
                            io.send(1, packet);
                            settle(turn);
                        }
                        if !separate || ticket > SAVE {
                            clock.now.set(2002);
                            settle(turn);
                        }
                        assert_eq!(clock.pending.get(), Some(ticket));
                        if applied {
                            clock.apply.set(Some(0..clock.units.get()));
                            settle(turn);
                        }
                        assert_eq!(clock.fault.get(), None);
                        assert_eq!(io.recv(0x82), None);
                    });
                    let done = ticket - 1 + u64::from(applied);
                    let (selected, p, c) = if done < PUBLISH {
                        (&initial, false, false)
                    } else if separate && done < SAVE + PUBLISH {
                        (&interim, palette_first, !palette_first)
                    } else {
                        (&expected, true, true)
                    };
                    assert!(
                        journal.selected() == selected,
                        "palette first {palette_first}, separate {separate}, ticket {ticket}, applied {applied}"
                    );
                    check_cold_colours(journal.selected(), p, c);
                }
            }
        }
    }
}
