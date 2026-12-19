use super::*;
use focus_protocol::image;
use hid_reports::Key;

fn tap(io: &Io, key: Key, modifier: Option<Key>) {
    let mut report = [0u8; 30];
    report[0] = 1;
    let empty = report;
    if let Some(modifier) = modifier {
        report[1] = 1 << (modifier as u8 - Key::LCtrl as u8);
        assert_eq!(io.recv(0x83).unwrap(), report);
    }
    let held = report;
    let usage = key as usize;
    report[2 + usage / 8] = 1 << (usage % 8);
    assert_eq!(io.recv(0x83).unwrap(), report);
    assert_eq!(io.recv(0x83).unwrap(), held);
    if modifier.is_some() {
        assert_eq!(io.recv(0x83).unwrap(), empty);
    }
}

fn gesture(peer: &mut Master<'_>, bridge: &Bridge, ms: &Cell<u32>, down: &[u8], hold: u32) {
    peer.send(HAS_KEYS, down);
    for i in 0..350 {
        if i == hold {
            peer.send(HAS_KEYS, UP);
        }
        ms.set(ms.get() + 1);
        bridge.tick(ms.get(), [true; 2]);
        (peer.poll)();
    }
}

pub(crate) fn stale_left_thumb(pages: &[u8; image::SIZE], seeded: bool) {
    boot_halves(
        || Some(image::restore(pages).unwrap()),
        |io, bridge, halves, ms, poll| {
            for (hold, key) in [(0, Key::A), (300, Key::D)] {
                gesture(
                    &mut master(halves, LEFT, poll),
                    bridge,
                    ms,
                    &[0, 0, 0, 0, 1],
                    hold,
                );
                if seeded {
                    tap(io, key, None);
                }
                assert_eq!(io.recv(0x83), None);
            }
        },
    );
}

pub(crate) fn partial_thumb(pages: &[u8; image::SIZE], previous: Option<Key>) {
    boot_halves(
        || Some(image::restore(pages).unwrap()),
        |io, bridge, halves, ms, poll| {
            gesture(
                &mut master(halves, RIGHT, poll),
                bridge,
                ms,
                &[0, 0, 0, 0, 1],
                0,
            );
            if let Some(key) = previous {
                tap(io, key, None);
            }
            assert_eq!(io.recv(0x83), None);
        },
    );
}

pub(crate) fn check(pages: &[u8; image::SIZE], text: &str) {
    let table = |name: &str| {
        text.lines()
            .find_map(|line| {
                let (cmd, data) = line.split_once(' ')?;
                (name == cmd).then(|| {
                    data.split(' ')
                        .map(|n| n.parse::<u8>().unwrap())
                        .collect::<Vec<_>>()
                })
            })
            .unwrap()
    };
    let palette = table("palette");
    let colours = table("colormap.map");
    boot_halves(
        || Some(image::restore(pages).unwrap()),
        |io, bridge, halves, ms, poll| {
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                assert_eq!(read_palette(&mut peer).as_slice(), palette);
                for command in [24, 25] {
                    for layer in 0..10 {
                        let packet = peer.read(command, true);
                        check_layer(&packet, hand, command, layer, |row, i| {
                            colours[row * 178 + i]
                        });
                    }
                }
                assert_eq!(peer.read(20, true), [153, 255, 0, 1]);
                mode(&mut peer, 0);
            }
            for (hand, hold) in [(LEFT, 0), (LEFT, 210), (RIGHT, 0)] {
                gesture(
                    &mut master(halves, hand, poll),
                    bridge,
                    ms,
                    &[0, 0, 0, 0, 1],
                    hold,
                );
                if hand == LEFT {
                    tap(
                        io,
                        if hold == 0 { Key::C } else { Key::V },
                        Some(Key::LCtrl),
                    );
                } else {
                    for key in [
                        Key::H,
                        Key::E,
                        Key::Y,
                        Key::Comma,
                        Key::Space,
                        Key::D,
                        Key::Y,
                        Key::G,
                        Key::M,
                        Key::A,
                        Key::T,
                        Key::E,
                    ] {
                        tap(
                            io,
                            key,
                            matches!(key, Key::H | Key::D).then_some(Key::RShift),
                        );
                    }
                }
                assert_eq!(io.recv(0x83), None);
            }
        },
    );
}

#[test]
fn persistence_partial_template_uses_previous_hold_and_macro_after_restart() {
    use crate::persistence::{flush, reboot, start};
    use image::{
        template::{References, Supplied},
        writer::Writer,
    };
    for (hold, letter) in [(Key::D, Key::T), (Key::E, Key::Y)] {
        let (mut writer, pages) = start();
        crate::session_with(Some(&mut writer.focus), |io, _, poll| {
            upload_colours(io, poll);
            request(
                io,
                poll,
                &format!("macros.map 5 0 5 0 8 {} 0 0\n", letter as u8),
            );
            request(
                io,
                poll,
                &format!("superkeys.map 4 7 1 1 1 1 5 {} 1 1 1 1\n", hold as u8),
            );
        });
        let pages = flush(writer, pages);
        for binding in [53853, 53852, 53980] {
            boot_halves(
                || {
                    let mut writer = Writer::open(&pages).unwrap();
                    crate::session_with(Some(&mut writer.focus), |io, _, poll| {
                        request(io, poll, "macros.map 5 210 93 0\n");
                        request(io, poll, "superkeys.map 53852 7 1 1 1 1 6\n");
                        let mut keys = [0; 16];
                        keys[0] = 53981;
                        keys[15] = binding;
                        crate::lighting::map_keys(io, poll, &keys);
                    });
                    let cold = reboot(writer, pages);
                    let supplied = Supplied {
                        macro_bytes: 4,
                        superkey_words: 7,
                    };
                    assert_eq!(
                        supplied.references(&cold),
                        References {
                            stock_cache: image::template::StockCache::RetainedEnd,
                            retained_macros: 1,
                            incomplete_superkeys: 1,
                            missing_macros: 0,
                            ..Default::default()
                        }
                    );
                    Some(cold)
                },
                |io, bridge, halves, ms, poll| {
                    startup_both(halves, poll);
                    for (hand, duration, key) in
                        [(LEFT, 0, Key::C), (LEFT, 300, hold), (RIGHT, 0, letter)]
                    {
                        gesture(
                            &mut master(halves, hand, poll),
                            bridge,
                            ms,
                            &[1, 0, 0, 0, 0],
                            duration,
                        );
                        tap(io, key, None);
                        assert_eq!(io.recv(0x83), None);
                    }
                },
            );
        }
    }
}

#[test]
fn persistence_omitted_combo_calls_retained_macro_on_both_halves() {
    use crate::persistence::{flush, reboot, start};
    use image::{
        template::{References, Supplied},
        writer::Writer,
    };
    let (mut writer, pages) = start();
    crate::session_with(Some(&mut writer.focus), |io, _, poll| {
        upload_colours(io, poll);
        request(io, poll, "macros.map 5 0 5 0 8 23 0 0\n");
        request(io, poll, "combos.map 1 0 15 255 255 255 255 0 1 53852\n");
    });
    let pages = flush(writer, pages);
    for (prefix, expected, retained) in [
        ("5 210 93 0", Some(Key::T), true),
        ("5 210 93 0 0", None, false),
        ("5 210 93 0 8 28 0 0", Some(Key::Y), false),
    ] {
        boot_halves(
            || {
                let mut writer = Writer::open(&pages).unwrap();
                crate::session_with(Some(&mut writer.focus), |io, _, poll| {
                    request(io, poll, &format!("macros.map {prefix}\n"));
                    let mut keys = [0; 16];
                    keys[0] = Key::A as u16;
                    keys[15] = Key::B as u16;
                    crate::lighting::map_keys(io, poll, &keys);
                });
                let cold = reboot(writer, pages);
                let supplied = Supplied {
                    macro_bytes: prefix.split_whitespace().count(),
                    superkey_words: 0,
                };
                assert_eq!(
                    supplied.references(&cold),
                    References {
                        stock_cache: if retained {
                            image::template::StockCache::RetainedEnd
                        } else {
                            image::template::StockCache::Fits
                        },
                        retained_combo_macros: usize::from(retained),
                        missing_combo_macros: usize::from(expected.is_none()),
                        ..Default::default()
                    }
                );
                Some(cold)
            },
            |io, bridge, halves, ms, poll| {
                startup_both(halves, poll);
                for first in [LEFT, RIGHT] {
                    let second = if first == LEFT { RIGHT } else { LEFT };
                    for hand in [first, second] {
                        master(halves, hand, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]);
                    }
                    for hand in [first, second] {
                        master(halves, hand, poll).send(HAS_KEYS, UP);
                    }
                    for _ in 0..150 {
                        ms.set(ms.get() + 1);
                        bridge.tick(ms.get(), [true; 2]);
                        poll();
                    }
                    if let Some(key) = expected {
                        tap(io, key, None);
                    }
                    assert_eq!(io.recv(0x83), None);
                }
            },
        );
    }
}
