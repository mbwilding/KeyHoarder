#![cfg(feature = "radio-trial")]

#[path = "support/cable.rs"]
mod cable;

use cable::Cable;
use core::task::Poll;
use defy_half::Half;
use dygma_device::defy::trial::menu;
use dygma_neuron_wireless::{
    Events, ble_host::pairing::Keypad, bridge::Bridge, connection::channel::Choice,
};
use dygma_protocol::{Error, Side};
use dygma_split_link::wired::Port;
use embassy_futures::poll_once;

#[test]
fn either_half_selects_the_same_slot_across_a_brief_cable_rejoin() {
    for slot in 0..5 {
        for (side, key) in [(0, 1 + slot), (1, 5 - slot)] {
            for saved in [false, true] {
                select_slot(slot, side, key, saved);
            }
        }
    }
}

fn select_slot(slot: u8, side: usize, key: u8, saved: bool) {
    let mut occupied = [!saved; 5];
    occupied[usize::from(slot)] = saved;
    let expected = if saved {
        Choice::Reconnect(slot)
    } else {
        Choice::Pair(slot)
    };
    for missed in [None, Some(0), Some(1)] {
        let events = Events::new();
        let pad = Keypad::default();
        let bridge = Bridge::pairing(&events, &pad);
        let mut halves = [Side::Left, Side::Right].map(Half::new);
        let mut menu = core::pin::pin!(pad.choose(occupied));
        let mut result = Poll::Pending;
        for now in 0..1250 {
            bridge.tick(now, [true; 2]);
            for (i, port) in [Port::One, Port::Two].into_iter().enumerate() {
                let mut rows = [0; 5];
                if i == side && (100..1100).contains(&now) {
                    rows[0] = 1 << key;
                }
                let lost = missed == Some(i) && now == 550;
                let mut cable = Cable((!lost).then_some(&bridge), port, now);
                let sent = halves[i].scan(&mut cable, now, rows);
                if lost {
                    assert_eq!(sent, Err(Error::Truncated));
                } else {
                    sent.unwrap();
                }
            }
            if now == 90 {
                for (hand, half) in halves.iter().enumerate() {
                    let index = if hand == 0 { slot + 1 } else { 5 - slot } as usize;
                    let lights = half.lights();
                    assert_eq!(
                        lights.rgbw(index),
                        if saved {
                            [0, 0, 0, 255]
                        } else {
                            [0, 0, 255, 0]
                        }
                    );
                    assert_eq!(
                        lights.rgbw(index + 7),
                        if saved { [255, 0, 0, 0] } else { [0; 4] }
                    );
                    assert_eq!(lights.strip_buffer(255), [0; 53]);
                }
            }
            if result.is_pending() {
                result = poll_once(menu.as_mut());
                if result.is_ready() {
                    assert!(now >= 1100);
                }
            }
        }
        for half in &halves {
            assert_eq!(
                half.lights()
                    .strip_buffer(255)
                    .iter()
                    .filter(|&&pixel| pixel != 0)
                    .count(),
                2
            );
        }
        assert_eq!(
            result,
            Poll::Ready(expected),
            "side {side}, key {key}, lost socket {missed:?}"
        );
        let flags = menu::READY | menu::PRESSED | menu::SELECTING;
        assert_eq!(
            pad.menu_detail(),
            flags
                | if missed.is_some() {
                    menu::INTERRUPTED
                } else {
                    0
                }
        );
    }
}

#[test]
fn reconnects_during_one_press_do_not_type_the_key_again() {
    use dygma_neuron_wireless::bluetooth::{Endpoint, Input, Progress};
    use keyboard_engine::geometry::{COLUMNS, KEYS};

    for hand in 0..2 {
        let mut events = Events::new();
        let mut map = [0; KEYS];
        map[COLUMNS + 2] = 4;
        map[COLUMNS + 13] = 4;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let mut endpoint = Some(Endpoint::new(&mut events));
        let pad = Keypad::default();
        let bridge = Bridge::pairing(endpoint.as_ref().unwrap().events(), &pad);
        let mut halves = [Side::Left, Side::Right].map(Half::new);
        let mut reports = Vec::new();
        let mut connection = None;
        for now in 0..450 {
            if now == 120 {
                assert!(pad.resume());
                let mut session = endpoint.take().unwrap().encrypted();
                session.subscribe(Input::Keyboard, true);
                connection = Some(session);
            }
            bridge.tick(now, [true; 2]);
            for (i, port) in [Port::One, Port::Two].into_iter().enumerate() {
                let mut rows = [0; 5];
                if i == 0 && (40..140).contains(&now) {
                    rows[0] = 1 << 1;
                }
                if i == hand && ((230..315).contains(&now) || (325..345).contains(&now)) {
                    rows[1] = 1 << 2;
                }
                let missed = i == hand && matches!(now, 242 | 263 | 284 | 305);
                let mut cable = Cable((!missed).then_some(&bridge), port, now);
                let result = halves[i].scan(&mut cable, now, rows);
                if !missed {
                    result.unwrap();
                }
            }
            if let Some(session) = &mut connection {
                loop {
                    let progress = session.service(29, |input, data| {
                        assert_eq!(input, Input::Keyboard);
                        reports.push((now, data[1]));
                        Ok::<_, ()>(())
                    });
                    if progress.unwrap() == Progress::Idle {
                        break;
                    }
                }
            }
        }
        assert_eq!(
            reports,
            [(120, 0), (234, 16), (319, 0), (329, 16), (349, 0)]
        );
    }
}

#[test]
fn advertising_waits_for_a_delayed_right_scanner_on_either_socket() {
    for [left, right] in [[Port::One, Port::Two], [Port::Two, Port::One]] {
        let events = Events::new();
        let pad = Keypad::temporary();
        let bridge = Bridge::pairing(&events, &pad);
        let mut left_half = Half::new(Side::Left);
        let mut right_half = Half::new(Side::Right);
        for now in 0..401 {
            bridge.tick(now, [true; 2]);
            left_half
                .scan(&mut Cable(Some(&bridge), left, now), now, [0; 5])
                .unwrap();
            if now < 350 {
                assert!(poll_once(pad.wait_ready()).is_pending());
                continue;
            }
            right_half
                .scan(&mut Cable(Some(&bridge), right, now), now, [0; 5])
                .unwrap();
        }
        assert!(poll_once(pad.wait_ready()).is_ready());
        assert!(pad.resume());
    }
}

#[test]
fn top_left_bluetooth_key_reopens_the_menu_then_exits_on_a_second_tap() {
    use dygma_neuron_wireless::bluetooth::Endpoint;
    use keyboard_engine::geometry::KEYS;
    let mut events = Events::new();
    let mut map = [0; KEYS];
    map[0] = hid_reports::names::BLUETOOTH_PAIRING;
    events.keyboard.borrow_mut().configure_keymap(&map);
    let mut endpoint = Endpoint::new(&mut events);
    let pad = Keypad::mapped();
    let bridge = Bridge::pairing(endpoint.events(), &pad);
    let mut halves = [Side::Left, Side::Right].map(Half::new);
    let mut scan = |now, down| {
        bridge.tick(now, [true; 2]);
        for (i, port) in [Port::One, Port::Two].into_iter().enumerate() {
            let mut cable = Cable(Some(&bridge), port, now);
            let rows = [u8::from(i == 0 && down), 0, 0, 0, 0];
            halves[i].scan(&mut cable, now, rows).unwrap();
        }
    };
    for saved in [true, false] {
        let connection = endpoint.reborrow().encrypted();
        assert!(pad.resume());
        let start = if saved { 0 } else { 200 };
        for t in 0..100 {
            scan(start + t, (50..80).contains(&t));
        }
        assert!(poll_once(pad.wait_for_usb()).is_ready());
        assert!(pad.reopen());
        drop(connection);
        let mut menu = core::pin::pin!(pad.choose([saved; 5]));
        assert!(poll_once(menu.as_mut()).is_pending());
        for t in 100..200 {
            scan(start + t, (140..170).contains(&t));
        }
        assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Exit));
    }
}

#[path = "pairing/dock.rs"]
mod dock;

#[test]
fn direct_cable_keeps_layer_colours_and_breathes_on_thumbs_and_strips() {
    let mut events = Events::new();
    events.load_settings(&mut keyboard_settings::Configuration::new());
    events.enable_bluetooth_controls();
    let pad = Keypad::direct(false);
    let saved = [false; 5];
    pad.start(saved, 0, 0);
    assert_eq!(poll_once(pad.choose(saved)), Poll::Ready(Choice::Pair(0)));
    let bridge = Bridge::pairing(&events, &pad);
    let mut halves = [Side::Left, Side::Right].map(Half::new);
    let mut high = 0;
    for now in 0..1200 {
        bridge.tick(now, [true; 2]);
        for (i, port) in [Port::One, Port::Two].into_iter().enumerate() {
            halves[i]
                .scan(&mut Cable(Some(&bridge), port, now), now, [0; 5])
                .unwrap();
            if now == 100 || now == 1000 {
                let lights = halves[i].lights();
                assert_eq!(lights.layer(), Some(0));
                assert_ne!(lights.rgbw(0), [0; 4]);
                let blue = lights.rgbw(27);
                assert_eq!(blue, [0, 0, blue[2], 0]);
                for led in 27..88 {
                    assert_eq!(lights.rgbw(led), blue);
                }
                if now == 100 {
                    high = blue[2];
                } else {
                    assert!(blue[2] < high / 3);
                }
            }
        }
    }
    assert!(poll_once(pad.wait_ready()).is_ready());
}
