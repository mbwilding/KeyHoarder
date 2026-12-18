use super::*;
use defy_core::{focus::image, hid::Key};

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
                master(halves, hand, poll).send(HAS_KEYS, &[0, 0, 0, 0, 1]);
                for i in 0..350 {
                    if i == hold {
                        master(halves, hand, poll).send(HAS_KEYS, UP);
                    }
                    ms.set(ms.get() + 1);
                    bridge.tick(ms.get(), [true; 2]);
                    poll();
                }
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
