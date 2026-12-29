mod remap;

use super::{Bridge, Half, Master, POLL, typing};
use crate::commands::{config_events, frames, post_reads, table_bytes, table_reads, table_writes};
use crate::{ConfigEvent, Events, Io, MockDriver, Usb, configure, drain, request};
use dygma_protocol::{HAS_KEYS, Packet};
use dygma_split_link::wired::Port;
use embassy_futures::join::join;
use std::{cell::Cell, pin::pin};

const LEFT: Port = Port::Two;
const RIGHT: Port = Port::One;
const UP: &[u8] = &[0; 5];
const RAINBOW_WAVE: [u8; 8] = [0x1e, 0xa2, 0x0a, 0xe5, 0, 0, 255, 40];

fn master<'a>(halves: &'a [Half; 2], hand: Port, poll: &'a mut dyn FnMut()) -> Master<'a> {
    Master {
        port: hand,
        half: &halves[hand.index()],
        poll,
    }
}

pub(crate) fn upload_colors(io: &Io, poll: &mut dyn FnMut()) {
    let palette = (1..=64)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let map = (0..1780)
        .map(|i| color(i / 178, i % 178).to_string())
        .collect::<Vec<_>>()
        .join(" ");
    for line in [
        format!("colormap.map {map}\n"),
        format!("palette {palette}\n"),
    ] {
        assert!(request(io, poll, &line).is_empty());
    }
}

fn with_halves(test: impl Fn(&Io, &Bridge, &[Half; 2], &Cell<u32>, &mut dyn FnMut())) {
    for [one, two] in [[RIGHT, LEFT], [LEFT, RIGHT]] {
        let driver = MockDriver::default();
        let io = driver.io();
        let events = Events::new();
        let mut device = Usb::new([0; 2], &events, &io);
        let bridge = Bridge::new(&events);
        let halves = [Half::default(), Half::default()];
        let ms = Cell::new(0);
        let mut settings = crate::shortcut_settings();
        let mut runtime = pin!(join(
            bridge.run(&halves[one.index()], &halves[two.index()], || ms.get()),
            device.run_with(driver, &mut settings)
        ));
        let mut poll = || drain(runtime.as_mut());
        configure(&io, &mut poll);
        upload_colors(&io, &mut poll);
        bridge.tick(0, [true; 2]);
        for hand in [LEFT, RIGHT] {
            assert_eq!(master(&halves, hand, &mut poll).handshake(), [1, 0, 1, 0]);
        }
        let mut left = master(&halves, LEFT, &mut poll);
        left.clock(&POLL);
        assert_eq!(left.read(51, true), [0]);
        assert_eq!(left.read(52, true), [1, 0, 1, 0]);
        test(&io, &bridge, &halves, &ms, &mut poll);
    }
}

pub(crate) fn color(layer: usize, position: usize) -> u8 {
    ((layer + position * 7) % 16) as u8
}

fn read_palette(peer: &mut Master<'_>) -> [u8; 64] {
    let mut received = [0; 64];
    for offset in [0, 6, 12] {
        let packet = peer.read(23, true);
        assert_eq!(packet[0], offset);
        let start = usize::from(offset) * 4;
        let end = (start + 24).min(64);
        received[start..end].copy_from_slice(&packet[1..]);
    }
    received
}

fn palette(peer: &mut Master<'_>, first: u8) {
    assert_eq!(read_palette(peer), std::array::from_fn(|i| first + i as u8));
}

fn layers(peer: &mut Master<'_>, command: u8) {
    for layer in 0..10 {
        let packet = peer.read(command, true);
        check_layer(&packet, peer.port, command, layer, color);
    }
}

pub(crate) fn check_layer(
    packet: &[u8],
    hand: Port,
    command: u8,
    layer: usize,
    index_at: impl Fn(usize, usize) -> u8,
) {
    let (start, len): (usize, usize) = match (command, hand) {
        (24, LEFT) => (0, 35),
        (24, RIGHT) => (35, 35),
        (25, LEFT) => (70, 53),
        (25, RIGHT) => (123, 53),
        _ => unreachable!(),
    };
    assert_eq!(packet.len(), 1 + len.div_ceil(2));
    assert_eq!(packet[0], layer as u8);
    for i in 0..len {
        let index = (packet[1 + i / 2] >> (4 * (i % 2))) & 15;
        assert_eq!(index, index_at(layer, start + i));
    }
    assert_eq!(packet.last().unwrap() >> 4, 0);
}

fn mode(peer: &mut Master<'_>, layer: u8) {
    let payload = peer.read(21, false);
    assert_eq!(payload.len(), 10);
    assert_eq!(&payload[..4], &0x244792f5u32.to_le_bytes());
    assert_eq!(payload[8], layer);
    assert_eq!(peer.clock(&POLL), [2, 0x82]);
}

fn finish(peer: &mut Master<'_>) {
    layers(peer, 25);
    assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
    mode(peer, 0);
}

fn startup(peer: &mut Master<'_>) {
    palette(peer, 1);
    layers(peer, 24);
    finish(peer);
}

fn startup_both(halves: &[Half; 2], poll: &mut dyn FnMut()) {
    for hand in [LEFT, RIGHT] {
        startup(&mut master(halves, hand, poll));
    }
}

#[test]
fn lighting_upload_tracks_logical_hands_and_preserves_usb_chords() {
    with_halves(|io, _, halves, _, poll| {
        let mut left = master(halves, LEFT, poll);
        palette(&mut left, 1);
        left.send(HAS_KEYS, &[0, 0, 0, 0, 1]);
        typing::reports(io, poll, &[(1, 0)]);
        let mut right = master(halves, RIGHT, poll);
        right.send(HAS_KEYS, &[0, 4, 0, 0, 0]);
        typing::reports(io, right.poll, &[(1, 8)]);
        startup(&mut right);
        right.send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(1, 0)]);
        let mut left = master(halves, LEFT, poll);
        left.send(HAS_KEYS, UP);
        typing::reports(io, left.poll, &[(0, 0)]);
        layers(&mut left, 24);
        finish(&mut left);
    });
}

#[test]
fn retry_replays_only_the_requesting_half_and_reconnect_restarts_at_palette_zero() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        let mut right = master(halves, RIGHT, poll);
        right.send(28, &[1]);
        right.send(21, &[1]);
        assert_eq!(right.clock(&POLL), [2, 0x82]);
        right.send(28, &[]);
        layers(&mut right, 24);
        palette(&mut right, 1);
        finish(&mut right);
        let mut left = master(halves, LEFT, poll);
        assert_eq!(left.clock(&POLL), [2, 0x82]);
        assert_eq!(left.clock(&POLL), [2, 0x82]);
        left.send(HAS_KEYS, &[0, 0, 0, 0, 1]);
        typing::reports(io, left.poll, &[(1, 0)]);
        left.send(28, &[]);
        assert_eq!(left.read(24, true)[0], 0);
        left.send(28, &[]);
        assert_eq!(left.read(24, true)[0], 1);
        left.request();
        ms.set(500);
        master(halves, RIGHT, poll).clock(&POLL);
        ms.set(1000);
        bridge.tick(ms.get(), [true; 2]);
        typing::reports(io, poll, &[(0, 0)]);
        let mut left = master(halves, LEFT, poll);
        assert_eq!(left.clock(&POLL), [34, 3]);
        assert_eq!(left.handshake(), [1, 0, 1, 0]);
        startup(&mut left);
    });
}

#[test]
fn changing_the_palette_preserves_an_armed_slot_and_delivers_the_latest_edit() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        for first in [65, 129] {
            let fields = (first..first + 64)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(request(io, poll, &format!("palette {fields}\n")).is_empty());
            ms.set(ms.get() + 1);
            bridge.tick(ms.get(), [true; 2]);
            if first == 65 {
                let mut left = master(halves, LEFT, poll);
                left.clock(&POLL);
                left.request();
            }
        }
        let old = master(halves, LEFT, poll).clock(&[0xff; 34]);
        let packet = Packet::from_spi_slot(old[2..].try_into().unwrap()).unwrap();
        assert_eq!((packet.command, packet.device, packet.more), (23, 5, true));
        assert_eq!(packet.payload[0], 0);
        assert_eq!(packet.payload[1..], (65..=88).collect::<Vec<_>>());
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            palette(&mut peer, 129);
            mode(&mut peer, 0);
        }
    });
}

#[test]
fn momentary_layer_and_next_effect_update_both_hands_without_reuploading_tables() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        let keys = format!("17451 17152 {}", "0 ".repeat(798));
        request(io, poll, &format!("keymap.custom {keys}\n"));
        for bits in [1, 0, 2] {
            master(halves, LEFT, poll).send(HAS_KEYS, &[bits, 0, 0, 0, 0]);
            ms.set(ms.get() + 1);
            bridge.tick(ms.get(), [true; 2]);
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                if bits == 2 {
                    assert_eq!(peer.read(21, false), RAINBOW_WAVE);
                } else {
                    mode(&mut peer, bits);
                }
            }
            if bits != 2 {
                assert_eq!(config_events(io), [ConfigEvent::Layer(bits)]);
            }
            assert_eq!(io.recv(0x81), None);
        }
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        master(halves, RIGHT, poll).send(21, &[0]);
        ms.set(ms.get() + 1);
        bridge.tick(ms.get(), [true; 2]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(21, false), RAINBOW_WAVE);
        }
    });
}

#[test]
fn effect_steps_send_only_the_selected_mode_to_both_hands() {
    let layer = &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 3, 0][..];
    let black = &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 0, 0, 0, 0][..];
    let white = &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 0, 0, 0, 255][..];
    let pairing = &[0xd4, 0x8e, 0x80, 0x1f, 0, 0, 0, 20, 0, 5, 6, 0, 0][..];
    let battery = &[0x07, 0x57, 0xb6, 0xe7, 0, 0, 0, 255, 0][..];
    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        request(io, poll, "layer.moveTo 3\n");
        for (argument, index, payload) in [
            ("previous", 8, black),
            ("p", 7, white),
            ("next", 0, layer),
            ("n", 1, &RAINBOW_WAVE),
            ("prev", 0, layer),
            ("10", 10, pairing),
            ("p", 9, battery),
            ("257", 1, &RAINBOW_WAVE),
            ("256", 0, layer),
            ("266", 10, pairing),
            ("next", 0, layer),
        ] {
            assert!(request(io, poll, &format!("led.mode {argument}\n")).is_empty());
            assert_eq!(
                request(io, poll, "led.mode\n"),
                format!("{index} ").as_bytes()
            );
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                assert_eq!(peer.read(21, false), payload);
                assert_eq!(peer.clock(&POLL), [2, 0x82]);
            }
        }
    });
}

#[test]
fn saving_mode_edits_reach_each_socket_and_leave_lighting_idle() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        for mode in [0, 1] {
            assert!(request(io, poll, &format!("power.battery_saving_mode {mode}\n")).is_empty());
            ms.set(ms.get() + 1);
            bridge.tick(ms.get(), [true; 2]);
            for hand in [RIGHT, LEFT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                assert_eq!(peer.read(42, false), [mode]);
            }
        }
    });
}

#[test]
fn suspend_blanks_and_resume_restores_both_halves() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        for online in [false, true] {
            io.event(if online {
                crate::Event::Resume
            } else {
                crate::Event::Suspend
            });
            poll();
            ms.set(ms.get() + 1);
            bridge.tick(ms.get(), [true; 2]);
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                assert_eq!(peer.read(52, true), [u8::from(online), 0, 1, 0]);
                if online {
                    assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
                    mode(&mut peer, 0);
                } else {
                    assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
                }
            }
        }
    });
}

#[test]
fn cabled_peers_keep_their_brightness_when_either_socket_changes() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        for command in [
            "lighting.wired.key_brightness 187\n",
            "lighting.wired.underglow_brightness 48\n",
            "lighting.wireless.key_brightness 82\n",
            "lighting.wireless.underglow_brightness 29\n",
        ] {
            request(io, poll, command);
        }
        for (time, inputs) in [
            (1, [true, true]),
            (2, [true, false]),
            (3, [true, true]),
            (4, [false, true]),
            (5, [true, true]),
        ] {
            ms.set(time);
            bridge.tick(ms.get(), inputs);
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                if time > 1 {
                    assert_eq!(
                        peer.read(52, true),
                        [1, 0, u8::from(inputs == [true; 2]), 0]
                    );
                }
                assert_eq!(peer.read(20, false), [187, 48, 0, 1]);
            }
        }
    });
}

#[test]
fn live_map_edits_and_host_requests_refresh_both_stock_receivers() {
    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        for line in ["led.mode 11\n", "led.mode 267\n", "led.mode 65535\n"] {
            assert_eq!(request(io, poll, line), b"false ");
        }
        assert_eq!(request(io, poll, "palette 255\n"), b"false ");
        assert_eq!(request(io, poll, "colormap.map 1\n"), b"false ");
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.clock(&POLL), [2, 0x82]);
        }
        request(io, poll, &format!("colormap.map {}\n", "9 ".repeat(1780)));
        request(io, poll, "layer.moveTo 2\n");
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            for (command, size) in [(24, 19), (25, 28)] {
                for layer in 0..10 {
                    let mut expected = vec![0x99; size];
                    expected[0] = layer;
                    expected[size - 1] = 9;
                    assert_eq!(peer.read(command, true), expected);
                }
            }
            assert_eq!(&peer.read(21, false)[8..], [2, 0]);
        }
        request(io, poll, "led.mode 1\n");
        master(halves, LEFT, poll).send(53, &[0]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(52, true), [1, 0, 1, 0]);
            assert_eq!(peer.read(21, false), RAINBOW_WAVE);
        }
    });
}

fn check_update(
    data: &[u8],
    hand: Port,
    command: u8,
    layer: usize,
    index_at: fn(usize, usize) -> u8,
) {
    assert_eq!(&data[..2], [34, 3]);
    let packet = Packet::from_spi_slot(data[2..].try_into().unwrap()).unwrap();
    assert_eq!(
        (packet.device, packet.command, packet.more),
        (5, command, true)
    );
    check_layer(packet.payload, hand, command, layer, index_at);
}

fn paired_layers(
    halves: &[Half; 2],
    command: u8,
    mut turn: impl FnMut(),
    index_at: fn(usize, usize) -> u8,
) {
    for layer in 0..10 {
        for mosi in [&POLL[..], &[2, 2], &[0xff; 34]] {
            for hand in [LEFT, RIGHT] {
                let half = &halves[hand.index()];
                let data = half.armed.borrow();
                if mosi.len() == 34 {
                    check_update(&data, hand, command, layer, index_at);
                } else {
                    assert_eq!(data.as_slice(), [2, 0x85]);
                }
                assert!(half.request.replace(Some(mosi.to_vec())).is_none());
            }
            turn();
            for half in halves {
                assert!(half.request.take().is_none());
                assert!(!half.armed.borrow().is_empty());
            }
        }
    }
}

#[test]
fn partial_edits_refresh_both_halves_without_clearing_untouched_colors() {
    const PREFIX: usize = 178 + 124;
    fn edited(layer: usize, position: usize) -> u8 {
        let current = color(layer, position);
        if layer * 178 + position < PREFIX {
            15 - current
        } else {
            current
        }
    }

    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        let mut rgbw: [u8; 64] = std::array::from_fn(|i| i as u8 + 1);
        for (i, byte) in rgbw[..28].iter_mut().enumerate() {
            *byte = 255 - i as u8;
        }
        let fields = |bytes: &[u8]| bytes.iter().map(|b| format!("{b} ")).collect::<String>();
        let indices: Vec<_> = (0..1780).map(|i| edited(i / 178, i % 178)).collect();
        for (name, table, prefix) in [
            ("palette", &rgbw[..], 28),
            ("colormap.map", &indices[..], PREFIX),
        ] {
            let write = format!("{name} {}\n", fields(&table[..prefix]).trim_end());
            assert!(request(io, poll, &write).is_empty());
            assert_eq!(
                request(io, poll, &format!("{name}\n")),
                fields(table).as_bytes()
            );
        }
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(read_palette(&mut peer), rgbw);
        }
        paired_layers(halves, 24, &mut *poll, edited);
        paired_layers(halves, 25, &mut *poll, edited);
        for hand in [LEFT, RIGHT] {
            mode(&mut master(halves, hand, poll), 0);
        }
    });
}

#[test]
fn blocked_color_reply_still_applies_the_map_immediately() {
    const CHUNK: usize = config_protocol::MAX_CHUNK;
    fn edited(layer: usize, position: usize) -> u8 {
        let original = color(layer, position);
        if layer * 178 + position < CHUNK {
            15 - original
        } else {
            original
        }
    }

    for reset in [false, true] {
        with_halves(|io, _, halves, _, poll| {
            startup_both(halves, poll);
            let values = (0..1780)
                .map(|i| format!("{} ", edited(i / 178, i % 178)))
                .collect::<String>();
            let (table, data) = table_bytes("colormap.map", &values);
            io.limit_in(0x82, 0);
            for frame in frames(0x7100, &table_writes(table, &data[..CHUNK])[0]) {
                io.send(0x01, &frame);
                poll();
            }
            for hand in [LEFT, RIGHT] {
                master(halves, hand, poll).clock(&POLL);
            }
            for command in [24, 25] {
                paired_layers(halves, command, &mut *poll, edited);
            }
            for hand in [LEFT, RIGHT] {
                mode(&mut master(halves, hand, poll), 0);
            }
            assert_eq!(io.recv(0x82), None);
            if reset {
                io.event(crate::Event::Reset);
                poll();
                crate::address_and_configure(io, poll);
                assert!(crate::commands::incoming(io).replies.is_empty());
            } else {
                io.limit_in(0x82, 128);
                poll();
                assert_eq!(crate::commands::incoming(io).replies, [0x7100]);
            }
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                for _ in 0..4 {
                    assert_eq!(peer.clock(&POLL), [2, 0x82]);
                }
            }
            assert!(crate::commands::incoming(io).replies.is_empty());
            assert_eq!(request(io, poll, "colormap.map\n"), values.as_bytes());
        });
    }
}

#[test]
fn paired_layer_reads_progress_during_table_upload_blocked_readback_and_retry() {
    fn edited(layer: usize, position: usize) -> u8 {
        10 + ((layer + position) % 6) as u8
    }

    with_halves(|io, _, halves, _, poll| {
        for hand in [LEFT, RIGHT] {
            palette(&mut master(halves, hand, poll), 1);
        }
        let macros = (0..2048).map(|i| (100 + i % 156) as u8).collect::<Vec<_>>();
        let mut upload = table_writes(config_protocol::Table::Macros, &macros)
            .iter()
            .enumerate()
            .flat_map(|(n, write)| frames(0x7100 + n as u16, write))
            .collect::<Vec<_>>()
            .into_iter();
        for command in [24, 25] {
            paired_layers(
                halves,
                command,
                || {
                    if let Some(frame) = upload.next() {
                        io.send(0x01, &frame);
                    }
                    poll();
                },
                color,
            );
        }
        assert_eq!(upload.next(), None);
        assert_eq!(crate::commands::incoming(io).replies.len(), 5);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
            mode(&mut peer, 0);
        }
        let values = (0..1780)
            .map(|i| format!("{} ", edited(i / 178, i % 178)))
            .collect::<String>();
        let (table, data) = table_bytes("colormap.map", &values);
        for (n, write) in table_writes(table, &data).iter().enumerate() {
            for frame in frames(0x7200 + n as u16, write) {
                io.send(0x01, &frame);
                poll();
            }
        }
        assert_eq!(crate::commands::incoming(io).replies.len(), 4);
        io.limit_in(0x82, 0);
        let readback = post_reads(io, 0x7300, &table_reads(table, &data));
        let mut readback = readback.iter();
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.send(28, &[]);
            peer.clock(&POLL);
        }
        paired_layers(
            halves,
            24,
            || {
                poll();
                assert_eq!(io.recv(0x82), None);
            },
            edited,
        );
        for hand in [LEFT, RIGHT] {
            palette(&mut master(halves, hand, poll), 1);
        }
        io.limit_in(0x82, 1);
        paired_layers(
            halves,
            25,
            || {
                poll();
                assert_eq!(io.recv(0x82).as_deref(), readback.next().map(|f| &f[..]));
            },
            edited,
        );
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
            mode(&mut peer, 0);
        }
        for frame in readback {
            poll();
            assert_eq!(io.recv(0x82).as_deref(), Some(&frame[..]));
        }
        poll();
        assert_eq!(io.recv(0x82), None);
    });
}

fn mixed_layers(
    io: &Io,
    halves: &[Half; 2],
    reader: Port,
    poll: &mut dyn FnMut(),
    index_at: fn(usize, usize) -> u8,
    mut transfer: impl FnMut(usize, &mut dyn FnMut()),
) {
    let (writer, down, pressed) = if reader == LEFT {
        (RIGHT, [0, 4, 0, 0, 0], (0, 8))
    } else {
        (LEFT, [0, 0, 0, 0, 1], (1, 0))
    };
    let taps = typing::frame(writer, HAS_KEYS, &[&down, UP, &down, UP]);
    let keys = &halves[writer.index()];
    let leds = &halves[reader.index()];
    master(halves, reader, poll).clock(&POLL);
    for turn in 0..60 {
        let phase = turn % 5;
        let mosi = match phase {
            1 => vec![2, 1],
            3 => taps.clone(),
            _ => POLL.to_vec(),
        };
        if phase >= 2 {
            assert_eq!(*keys.armed.borrow(), [2, 0x80]);
        }
        let read = [&POLL[..], &[2, 2], &[0xff; 34]][turn % 3];
        if read.len() == 34 {
            let command = if turn < 30 { 24 } else { 25 };
            check_update(
                &leds.armed.borrow(),
                reader,
                command,
                turn / 3 % 10,
                index_at,
            );
        } else {
            assert_eq!(*leds.armed.borrow(), [2, 0x85]);
        }
        assert!(keys.request.replace(Some(mosi)).is_none());
        assert!(leds.request.replace(Some(read.to_vec())).is_none());
        halves[turn % 2].delay.set(1 + (turn / 2 % 3) as u8);
        transfer(turn, poll);
        for half in halves {
            assert!(half.request.take().is_none());
            assert!(!half.armed.borrow().is_empty());
        }
        if phase == 3 {
            for (modifier, bits) in [pressed, (0, 0), pressed, (0, 0)] {
                let mut report = [0; 30];
                report[0] = 1;
                report[1] = modifier;
                report[4] = bits;
                assert_eq!(io.recv(0x81).unwrap(), report);
            }
        }
        assert_eq!(io.recv(0x81), None);
    }
}

#[test]
fn staggered_key_slots_and_lighting_reads_share_table_transfers() {
    fn edited(layer: usize, position: usize) -> u8 {
        10 + ((layer + position) % 6) as u8
    }

    for reader in [LEFT, RIGHT] {
        with_halves(|io, _, halves, _, poll| {
            startup_both(halves, poll);
            let colors = (0..1780)
                .map(|i| format!("{} ", edited(i / 178, i % 178)))
                .collect::<String>();
            let updated = "colormap.map 10 11\n";
            let macros = (0..2048)
                .map(|i| format!("{} ", 100 + i % 156))
                .collect::<String>();
            for (name, values) in [("colormap.map", &colors), ("macros.map", &macros)] {
                let uploading_colors = name == "colormap.map";
                let refresh = if uploading_colors {
                    "colormap.map 0 7\n"
                } else {
                    updated
                };
                io.limit_in(0x82, 64);
                assert!(request(io, poll, refresh).is_empty());
                let (table, data) = table_bytes(name, values);
                let writes = table_writes(table, &data);
                let mut upload = writes
                    .iter()
                    .enumerate()
                    .flat_map(|(n, write)| frames(0x7100 + n as u16, write))
                    .collect::<Vec<_>>()
                    .into_iter();
                // The color map must stay unapplied while the halves read it.
                let mut early = if uploading_colors {
                    frames(0x7100, &writes[0]).len() - 1
                } else {
                    usize::MAX
                };
                mixed_layers(
                    io,
                    halves,
                    reader,
                    poll,
                    if uploading_colors { color } else { edited },
                    |_, poll| {
                        if early > 0
                            && let Some(frame) = upload.next()
                        {
                            early -= 1;
                            io.send(0x01, &frame);
                        }
                        poll();
                    },
                );
                mode(&mut master(halves, reader, poll), 0);
                for frame in upload {
                    io.send(0x01, &frame);
                    poll();
                }
                assert_eq!(crate::commands::incoming(io).replies.len(), writes.len());
                if !uploading_colors {
                    assert!(request(io, poll, updated).is_empty());
                }
                io.limit_in(0x82, 0);
                let readback = post_reads(io, 0x7200, &table_reads(table, &data));
                let mut readback = readback.iter();
                mixed_layers(io, halves, reader, poll, edited, |turn, poll| {
                    if turn == 15 {
                        io.limit_in(0x82, 1);
                    }
                    poll();
                    if turn < 15 {
                        assert_eq!(io.recv(0x82), None);
                    } else {
                        assert_eq!(io.recv(0x82).as_deref(), readback.next().map(|f| &f[..]));
                    }
                });
                for frame in readback {
                    poll();
                    assert_eq!(io.recv(0x82).as_deref(), Some(&frame[..]));
                }
                mode(&mut master(halves, reader, poll), 0);
                assert_eq!(io.recv(0x82), None);
            }
            let writer = if reader == LEFT { RIGHT } else { LEFT };
            let mut peer = master(halves, writer, poll);
            for command in [24, 25] {
                for layer in 0..10 {
                    check_layer(&peer.read(command, true), writer, command, layer, edited);
                }
            }
            mode(&mut peer, 0);
        });
    }
}

#[test]
fn toggle_blanks_both_hands_and_restores_the_latest_edits() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        crate::lighting::map_keys(io, poll, &[0x4302]);
        master(halves, LEFT, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
        }
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        request(io, poll, "led.mode 1\n");
        request(io, poll, "lighting.wired.key_brightness 47\n");
        request(io, poll, "lighting.wired.underglow_brightness 23\n");
        assert_eq!(request(io, poll, "lighting.wired.key_brightness\n"), b"47 ");
        assert_eq!(request(io, poll, "led.mode\n"), b"1 ");
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
            assert_eq!(peer.clock(&POLL), [2, 0x82]);
        }
        master(halves, LEFT, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]);
        ms.set(1);
        bridge.tick(ms.get(), [true; 2]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, true), [47, 23, 0, 1]);
            assert_eq!(peer.read(21, false), RAINBOW_WAVE);
        }
        assert_eq!(io.recv(0x81), None);
    });
}

#[test]
fn new_half_connection_enables_lighting_after_manual_toggle() {
    with_halves(|io, _, halves, _, poll| {
        startup_both(halves, poll);
        crate::lighting::map_keys(io, poll, &[0x4302]);
        master(halves, LEFT, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
        }
        let mut right = master(halves, RIGHT, poll);
        assert_eq!(right.handshake(), [1, 0, 1, 0]);
        startup(&mut right);
        let mut left = master(halves, LEFT, poll);
        left.clock(&POLL);
        assert_eq!(left.read(51, true), [0]);
        assert_eq!(left.read(52, true), [1, 0, 1, 0]);
        assert_eq!(left.read(20, true), [255, 255, 0, 1]);
        mode(&mut left, 0);
    });
}

#[test]
fn idle_defaults_and_wired_wake_preserve_the_first_key() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        for (field, default) in [
            ("lighting.wired.idle_timeout_s", 0),
            ("lighting.wireless.idle_timeout_s", 300),
            ("power.sleep_enabled", 1),
            ("power.sleep_delay_s", 300),
        ] {
            assert_eq!(
                request(io, poll, &format!("{field}\n")),
                format!("{default} ").as_bytes()
            );
        }
        for line in [
            "lighting.wired.idle_timeout_s 1\n",
            "lighting.wireless.idle_timeout_s 0\n",
            "power.sleep_enabled 1\n",
            "power.sleep_delay_s 0\n",
        ] {
            request(io, poll, line);
        }
        for time in [500, 1000, 1001, 1500] {
            ms.set(time);
            bridge.tick(time, [true; 2]);
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                if time == 1001 {
                    assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
                } else {
                    assert_eq!(peer.clock(&POLL), [2, 0x82]);
                }
            }
        }
        master(halves, LEFT, poll).send(HAS_KEYS, &[0, 0, 0, 0, 1]);
        typing::reports(io, poll, &[(1, 0)]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
            mode(&mut peer, 0);
        }
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        typing::reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn mixed_reset_inputs_blank_then_send_one_sleep_packet_to_each_peer() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        for line in [
            "lighting.wired.idle_timeout_s 0\n",
            "lighting.wireless.idle_timeout_s 1\n",
            "power.sleep_enabled 1\n",
            "power.sleep_delay_s 1\n",
        ] {
            request(io, poll, line);
        }
        for time in [1, 500, 1001, 1002, 1500, 2002, 2003, 2500] {
            ms.set(time);
            bridge.tick(time, [false, true]);
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                match time {
                    1 => {
                        assert_eq!(peer.read(52, true), [1, 0, 0, 0]);
                        assert_eq!(peer.read(20, false), [255, 255, 0, 1]);
                    }
                    1002 => assert_eq!(peer.read(20, false), [0, 0, 0, 1]),
                    2003 => assert!(peer.read(4, false).is_empty()),
                    _ => assert_eq!(peer.clock(&POLL), [2, 0x82]),
                }
            }
        }
        master(halves, RIGHT, poll).send(HAS_KEYS, &[0, 4, 0, 0, 0]);
        typing::reports(io, poll, &[(0, 8)]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
            mode(&mut peer, 0);
            assert_eq!(peer.clock(&POLL), [2, 0x82]);
        }
    });
}

#[test]
fn wake_cancels_sleep_before_the_second_hand_reads_it() {
    with_halves(|io, bridge, halves, ms, poll| {
        startup_both(halves, poll);
        crate::lighting::map_keys(io, poll, &[0x4302, 0xe0]);
        request(io, poll, "power.sleep_enabled 1\n");
        request(io, poll, "power.sleep_delay_s 0\n");
        bridge.tick(0, [true, false]);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(52, true), [1, 0, 0, 0]);
            assert_eq!(
                peer.read(20, cfg!(feature = "radio-trial")),
                [255, 255, 0, 1]
            );
            if cfg!(feature = "radio-trial") {
                mode(&mut peer, 0);
            }
        }
        master(halves, LEFT, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]);
        master(halves, LEFT, poll).send(HAS_KEYS, UP);
        for hand in [LEFT, RIGHT] {
            let mut peer = master(halves, hand, poll);
            peer.clock(&POLL);
            assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
        }
        ms.set(1);
        bridge.tick(1, [true, false]);
        let mut right = master(halves, RIGHT, poll);
        right.clock(&POLL);
        assert!(right.read(4, false).is_empty());
        let mut left = master(halves, LEFT, poll);
        left.send(HAS_KEYS, &[2, 0, 0, 0, 0]);
        typing::reports(io, left.poll, &[(1, 0)]);
        assert_eq!(left.clock(&POLL), [2, 0x82]);
        assert_eq!(left.clock(&POLL), [2, 0x82]);
    });
}

#[test]
fn fresh_registration_resets_idle_but_repeating_the_handshake_does_not() {
    for fresh in [false, true] {
        with_halves(|io, bridge, halves, ms, poll| {
            startup_both(halves, poll);
            request(io, poll, "lighting.wired.idle_timeout_s 1\n");
            ms.set(700);
            bridge.tick(700, [true; 2]);
            let mut right = master(halves, RIGHT, poll);
            if fresh {
                right.send(3, &[]);
            }
            assert_eq!(right.handshake(), [1, 0, 1, 0]);
            startup(&mut right);
            let mut left = master(halves, LEFT, poll);
            left.clock(&POLL);
            assert_eq!(left.read(51, true), [0]);
            assert_eq!(left.read(52, false), [1, 0, 1, 0]);
            for time in [1001, 1701] {
                ms.set(time);
                bridge.tick(time, [true; 2]);
                for hand in [LEFT, RIGHT] {
                    let mut peer = master(halves, hand, poll);
                    peer.clock(&POLL);
                    if (time == 1701) == fresh {
                        assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
                    } else {
                        assert_eq!(peer.clock(&POLL), [2, 0x82]);
                    }
                }
            }
        });
    }
}

#[test]
fn resolved_input_wakes_both_halves_independently_of_hid_reporting() {
    enum Input {
        TapHold,
        Chord,
        Macro,
    }
    for input in [Input::TapHold, Input::Chord, Input::Macro] {
        with_halves(|io, bridge, halves, ms, poll| {
            startup_both(halves, poll);
            request(io, poll, "lighting.wired.idle_timeout_s 1\n");
            match input {
                Input::TapHold => crate::lighting::map_keys(io, poll, &[0xc015]),
                Input::Chord => {
                    crate::lighting::map_keys(io, poll, &[4, 5]);
                    let chord = format!("1 0 1 255 255 255 255 0 1 6 {}", "0 ".repeat(279));
                    request(io, poll, &format!("chords.map {chord}\n"));
                }
                Input::Macro => {
                    request(io, poll, "macros.map 9 6 4 11 7 4 11 0\n");
                }
            }
            for time in [500, 1001] {
                ms.set(time);
                bridge.tick(time, [true; 2]);
                for hand in [LEFT, RIGHT] {
                    let mut peer = master(halves, hand, poll);
                    peer.clock(&POLL);
                    if time == 1001 {
                        assert_eq!(peer.read(20, false), [0, 0, 0, 1]);
                    }
                }
            }
            match input {
                Input::Macro => {
                    request(io, poll, "macros.trigger 0\n");
                }
                _ => master(halves, LEFT, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]),
            }
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                assert_eq!(peer.clock(&POLL), [2, 0x82]);
            }
            assert_eq!(io.recv(0x81), None);
            ms.set(1002);
            bridge.tick(1002, [true; 2]);
            match input {
                Input::TapHold => master(halves, LEFT, poll).send(HAS_KEYS, UP),
                Input::Chord => master(halves, LEFT, poll).send(HAS_KEYS, &[3, 0, 0, 0, 0]),
                Input::Macro => assert_eq!(io.recv(0x81), None),
            }
            for hand in [LEFT, RIGHT] {
                let mut peer = master(halves, hand, poll);
                peer.clock(&POLL);
                assert_eq!(peer.read(20, true), [255, 255, 0, 1]);
                mode(&mut peer, 0);
            }
            if matches!(input, Input::Macro) {
                assert_eq!(io.recv(0x81), None);
                ms.set(1003);
                bridge.tick(1003, [true; 2]);
                poll();
            }
            let usage = if matches!(input, Input::Chord) { 6 } else { 4 };
            assert_eq!(&io.recv(0x81).unwrap()[..3], &[1, 0, 1 << usage]);
        });
    }
}

#[test]
fn macro_replacement_restores_wired_layer_and_follow() {
    for explicit in ["9 ", ""] {
        for action in [43, 76] {
            for stalled in [false, true] {
                with_halves(|io, bridge, halves, ms, poll| {
                    startup_both(halves, poll);
                    request(
                        io,
                        poll,
                        &format!("macros.map {explicit}3 68 {action} 2 3 232 0 0\n"),
                    );
                    request(io, poll, "macros.trigger 0\n");
                    if stalled {
                        io.limit_in(0x81, 0);
                    }
                    for layer in [1, 0] {
                        if layer == 0 {
                            crate::commands::replace_macros(io, &[8, 4, 0, 0]);
                            poll();
                        }
                        ms.set(ms.get() + 1);
                        bridge.tick(ms.get(), [true; 2]);
                        for hand in [LEFT, RIGHT] {
                            let mut peer = master(halves, hand, poll);
                            peer.clock(&POLL);
                            mode(&mut peer, layer);
                        }
                        crate::lighting::layer_event(io, layer);
                        assert_eq!(io.recv(0x81), None);
                    }
                    if stalled {
                        io.limit_in(0x81, 1);
                        poll();
                    }
                    assert_eq!(
                        crate::commands::incoming(io).replies,
                        [crate::commands::QUERY]
                    );
                    assert_eq!(
                        request(io, poll, "layer.state\n"),
                        format!("1 {}", "0 ".repeat(31)).as_bytes()
                    );
                    assert_eq!(io.recv(0x81), None);
                    for hand in [LEFT, RIGHT] {
                        assert_eq!(master(halves, hand, poll).clock(&POLL), [2, 0x82]);
                    }
                });
            }
        }
    }
}

#[test]
fn macro_replacement_restores_a_physical_layer_until_release() {
    for hand in [LEFT, RIGHT] {
        with_halves(|io, bridge, halves, ms, poll| {
            startup_both(halves, poll);
            let mut keys = [0; 16];
            keys[if hand == LEFT { 0 } else { 15 }] = 17451;
            crate::lighting::map_keys(io, poll, &keys);
            request(io, poll, "macros.map 9 4 68 43 2 3 232 0 0\n");
            for (step, layer) in [1, 0, 1, 0].into_iter().enumerate() {
                match step {
                    0 => master(halves, hand, poll).send(HAS_KEYS, &[1, 0, 0, 0, 0]),
                    1 => {
                        request(io, poll, "macros.trigger 0\n");
                    }
                    2 => {
                        crate::commands::replace_macros(io, &[8, 4, 0, 0]);
                        poll();
                    }
                    _ => master(halves, hand, poll).send(HAS_KEYS, UP),
                }
                ms.set(ms.get() + 1);
                bridge.tick(ms.get(), [true; 2]);
                for side in [LEFT, RIGHT] {
                    let mut peer = master(halves, side, poll);
                    peer.clock(&POLL);
                    mode(&mut peer, layer);
                }
                crate::lighting::layer_event(io, layer);
                assert_eq!(io.recv(0x81), None);
            }
            assert_eq!(
                crate::commands::incoming(io).replies,
                [crate::commands::QUERY]
            );
        });
    }
}
