use super::*;
use dygma_split_link::ScanMatrix;
use focus_protocol::image::{SIZE, ble};

fn board() -> Signals {
    Signals {
        wireless_board: true,
        connectors: [true, false],
        battery_status: [0, 4],
        ..Signals::default()
    }
}

fn start(force: bool) -> Selector {
    let mut image = [0xff; SIZE];
    ble::replay(&mut image).unwrap();
    ble::set_force(&mut image, force);
    Selector::new(ble::replay(&mut image).unwrap().force_ble)
}

fn advance(model: &mut Selector, now: u32, signals: Signals, count: usize) {
    for _ in 0..count {
        assert_eq!(model.step(now, signals), Effects::default());
    }
}

#[test]
fn forced_start_ignores_usb_and_keeps_the_boot_flag_cached() {
    let mut model = start(true);
    let mut signals = Signals {
        usb_ready: true,
        request_mode: true,
        ..board()
    };
    advance(&mut model, 0, signals, 2);
    assert_eq!(
        model.step(0, signals).action,
        Some(Action::StartBleAndClearForce)
    );
    signals.ble = Ble::Advertising;
    signals.request_mode = false;
    advance(&mut model, 249, signals, 1);
    assert_eq!(model.step(250, signals).refresh_mode, 1);
    let host = model.step(250, signals);
    assert_eq!(host.notify_host, Some(true));
    assert_eq!(host.action, None);
    assert!(model.mode_requested);
}

#[test]
fn usb_selects_rf_and_requested_reports_do_not_restart_it() {
    let mut model = start(false);
    let mut signals = Signals {
        usb_ready: true,
        ..board()
    };
    advance(&mut model, 249, signals, 4);
    signals.request_mode = true;
    assert_eq!(model.step(250, signals).refresh_mode, 1);
    signals.request_mode = false;
    assert_eq!(
        model.step(250, signals),
        Effects {
            action: Some(Action::StartRf),
            notify_host: Some(true),
            refresh_mode: 1
        }
    );
    signals.rf_started = true;
    signals.request_host = true;
    advance(&mut model, 251, signals, 1);
    signals.request_host = false;
    advance(&mut model, 499, signals, 1);
    advance(&mut model, 500, signals, 1);
    let result = model.step(500, signals);
    assert_eq!(result.notify_host, Some(true));
    assert_eq!(result.action, None);
    signals.usb_ready = false;
    advance(&mut model, 750, signals, 2);
    assert_eq!(model.step(750, signals).notify_host, Some(false));
}

#[test]
fn timeout_uses_uptime_and_host_sampling_wraps() {
    for (time, phase) in [(500, Phase::CheckUsb), (501, Phase::Connectors)] {
        let mut model = start(false);
        advance(&mut model, time, board(), 5);
        assert_eq!(model.phase(), phase);
    }
    let signals = Signals {
        wireless_board: false,
        ..board()
    };
    let mut model = start(false);
    advance(&mut model, u32::MAX - 100, signals, 4);
    advance(&mut model, 148, signals, 1);
    assert_eq!(model.phase(), Phase::CheckUsb);
    advance(&mut model, 149, signals, 1);
    assert_eq!(model.phase(), Phase::Board);
}

#[test]
fn automatic_ble_requires_one_connector_and_no_usb_power_status() {
    let mut allowed = 0;
    for left in [false, true] {
        for right in [false, true] {
            for l in 0..=4 {
                for r in 0..=4 {
                    let mut model = start(false);
                    let signals = Signals {
                        connectors: [left, right],
                        battery_status: [l, r],
                        ..board()
                    };
                    advance(&mut model, 501, signals, 6);
                    if left != right && ![l, r].iter().any(|status| [1, 2].contains(status)) {
                        assert_eq!(
                            model.step(501, signals).action,
                            Some(Action::StartBleAndClearForce)
                        );
                        allowed += 1;
                    } else {
                        assert_eq!(model.phase(), Phase::Pairing);
                    }
                }
            }
        }
    }
    assert_eq!(allowed, 18);
}

#[test]
fn stock_denial_can_leave_selector_stuck_after_a_cable_change() {
    let mut model = start(false);
    let both = Signals {
        connectors: [true, true],
        ..board()
    };
    advance(&mut model, 501, both, 7);
    advance(&mut model, 751, board(), 4);
    assert_eq!(model.phase(), Phase::Connectors);
    let back = Signals {
        usb_ready: true,
        request_host: true,
        ..board()
    };
    advance(&mut model, 2000, back, 64);
    assert_eq!(model.phase(), Phase::Connectors);
    advance(&mut model, 2000, both, 3);
    assert_eq!(model.phase(), Phase::Notify);
}

#[test]
fn host_notification_can_override_disconnect_reset_for_one_check() {
    let mut model = start(false);
    let signals = Signals {
        ble: Ble::Connected,
        connectors: [false, false],
        ..board()
    };
    advance(&mut model, 250, signals, 2);
    assert_eq!(model.step(250, signals).refresh_mode, 1);
    assert_eq!(model.phase(), Phase::Notify);
    assert_eq!(model.step(250, signals).notify_host, Some(true));
    advance(&mut model, 250, signals, 1);
    assert_eq!(model.step(500, signals).refresh_mode, 1);
    assert_eq!(model.phase(), Phase::Reset);
    assert_eq!(model.step(500, signals).action, Some(Action::Reset));
}

#[test]
fn restored_rf_power_matches_the_stock_startup_decision_for_every_byte() {
    use focus_protocol::image::{boot, journal::Journal};
    let mut image = *Journal::factory().selected();
    for stored in 0..=255u8 {
        image[1660] = stored;
        let mut startup = boot::replay(&image).unwrap();
        let active = startup.buffer[1660];
        assert_eq!(active, if stored == 255 { 0 } else { stored });
        assert_eq!(
            radio_power_dbm(stored),
            match active {
                0 => Some(0),
                1 => Some(4),
                2 => Some(8),
                _ => None,
            }
        );
        for &byte in b"wireless.rf.power" {
            assert!(startup.focus.push(byte).is_none());
        }
        let reply = startup.focus.push(b'\n').unwrap();
        let value = core::str::from_utf8(reply.strip_suffix(b" \r\n.\r\n").unwrap())
            .unwrap()
            .parse::<u8>()
            .unwrap();
        assert_eq!(value, active);
    }
}

#[test]
fn power_loss_before_the_force_clear_is_saved_repeats_ble_startup() {
    use focus_protocol::image::{
        eeprom::{Eeprom, Operation, Outcome},
        journal::Journal,
    };
    let mut image = *Journal::factory().selected();
    ble::replay(&mut image).unwrap();
    ble::reconcile(&mut image, &[1, 2, 3]);
    let mut storage = Eeprom::begin(image);
    ble::set_force(&mut image, true);
    storage.put(&image);
    storage.commit(0);
    assert_eq!(storage.flush(), Operation::Erase);
    assert_eq!(storage.finish(Outcome::Completed), Operation::Write);
    assert_eq!(storage.finish(Outcome::Completed), Operation::Idle);
    let usb = Signals {
        usb_ready: true,
        ..board()
    };
    let boot = |pages: &[u8; SIZE]| {
        let mut scratch = *pages;
        let state = ble::replay(&mut scratch).unwrap();
        assert_eq!(state.referenced, [true, true, true, false, false]);
        let mut model = Selector::new(state.force_ble);
        advance(&mut model, 0, usb, 2);
        model.step(0, usb).action
    };
    assert_eq!(boot(storage.pages()), Some(Action::StartBleAndClearForce));
    storage = Eeprom::begin(*storage.pages());
    storage.poll(0);
    ble::set_force(&mut image, false);
    storage.put(&image);
    storage.commit(57);
    assert_eq!(storage.poll(1057), Operation::Idle);
    assert_eq!(boot(storage.pages()), Some(Action::StartBleAndClearForce));
    assert_eq!(storage.poll(1058), Operation::Erase);
    assert_eq!(storage.finish(Outcome::Completed), Operation::Write);
    assert_eq!(storage.finish(Outcome::Completed), Operation::Idle);
    assert_eq!(boot(storage.pages()), None);
}

#[test]
fn interrupted_force_flag_publication_dispatches_the_selected_mode_before_repair() {
    use focus_protocol::image::{
        journal::{Journal, Progress, Session},
        writer::{Completion, Input},
    };
    let usb = Signals {
        usb_ready: true,
        ..board()
    };
    assert!(usb.requests_ble_restart(0xd35d, 2));
    let mut normal = *Journal::factory().selected();
    ble::replay(&mut normal).unwrap();
    ble::reconcile(&mut normal, &[1, 2, 3]);
    let mut forced = normal;
    ble::set_force(&mut forced, true);
    let boot = |journal: &Journal| {
        let mut scratch = *journal.selected();
        let metadata = ble::replay(&mut scratch).unwrap();
        assert!(!metadata.initialised);
        assert_eq!(metadata.referenced, [true, true, true, false, false]);
        let mut model = Selector::new(metadata.force_ble);
        (0..5).find_map(|_| model.step(250, usb).action).unwrap()
    };

    for enabling in [true, false] {
        let (old, new) = if enabling {
            (&normal, &forced)
        } else {
            (&forced, &normal)
        };
        let mut journal = Journal::new(*old).unwrap();
        let mut session = Session::open(&mut journal).unwrap();
        session
            .split()
            .1
            .edit_ble(ble::Edit::Force(enabling), 57)
            .unwrap();
        if enabling {
            session.request_reset();
        } else {
            assert_eq!(session.poll(1057), Progress::Wait(1));
        }
        let now = if enabling { 57 } else { 1058 };
        let mut cuts = 0;
        let mut repeats = 0;
        let mut finished = false;
        for _ in 0..512 {
            let (focus, mut controller) = session.split();
            match controller.poll_deferred(&mut Input::Live(focus), now) {
                Progress::More => continue,
                Progress::Submitted(ticket) => {
                    cuts += 1;
                    let mut cut = controller.journal().clone();
                    let expected = if ticket <= 34 { old } else { new };
                    assert!(cut.selected() == expected);
                    let action = boot(&cut);
                    let start_ble = expected == &forced;
                    assert_eq!(
                        action,
                        if start_ble {
                            Action::StartBleAndClearForce
                        } else {
                            Action::StartRf
                        }
                    );
                    let mut restart = Session::open(&mut cut).unwrap();
                    if start_ble {
                        repeats += 1;
                        restart
                            .split()
                            .1
                            .edit_ble(ble::Edit::Force(false), 57)
                            .unwrap();
                    }
                    let mut settled = false;
                    for _ in 0..512 {
                        match restart.poll(1057) {
                            Progress::More => continue,
                            Progress::Wait(1) if start_ble => (),
                            Progress::Idle if !start_ble => (),
                            other => panic!("{other:?}"),
                        }
                        settled = true;
                        break;
                    }
                    assert!(settled);
                    assert!(!restart.journal().recovering());
                    assert!(restart.journal().selected() == expected);
                    assert_eq!(boot(restart.journal()), action);
                    assert!((0..512).any(|_| match restart.poll(1058) {
                        Progress::Idle => true,
                        Progress::More => false,
                        other => panic!("{other:?}"),
                    }));
                    assert!(restart.journal().selected() == &normal);
                    assert_eq!(boot(restart.journal()), Action::StartRf);
                    assert!(controller.complete(now, ticket, Completion::Success));
                }
                step => {
                    assert_eq!(
                        step,
                        if enabling {
                            Progress::ResetReady
                        } else {
                            Progress::Idle
                        }
                    );
                    finished = true;
                    break;
                }
            }
        }
        assert!(finished);
        assert_eq!((cuts, repeats), (68, 34));
        assert!(session.journal().selected() == new);
    }
}

#[test]
fn rf_key_on_cable_arrival_precedes_disconnect_and_wired_probe() {
    use link::{Backend, Handshake, Link, Signals, State};
    let mut side = Link::default();
    let rf = Signals {
        rf: true,
        can_send: true,
        ..Signals::default()
    };
    side.enable(Backend::Rf);
    side.step(0, rf);
    assert_eq!(side.mode, Some(Backend::Rf));
    assert_eq!(side.step(1, rf).send, Some(1));
    assert_eq!(side.state, State::Disconnecting);
    let early = side.step(
        2,
        Signals {
            command: Some(2),
            ..rf
        },
    );
    assert!(early.detach && !early.read && !early.unregister_spi);
    assert_eq!(early.callback, None);
    assert_eq!(side.state, State::Detached);
    side.step(3, rf);
    assert_eq!(side.step(4, rf).send, Some(1));
    let ack = side.step(
        5,
        Signals {
            command: Some(2),
            ..rf
        },
    );
    assert_eq!((ack.send, ack.callback), (Some(2), Some(2)));
    assert_eq!(side.state, State::Connected);

    let both = Signals {
        spi: true,
        command: Some(10),
        ..rf
    };
    assert_eq!(side.step(6, both).callback, Some(10));
    assert_eq!(side.state, State::Disconnecting);
    assert!(!side.step(7, both).read);
    assert_eq!(side.handshake, Handshake::Disconnect);
    let released = side.step(8, both);
    assert_eq!(released.callback, Some(3));
    assert!(released.detach && !released.unregister_spi);
    assert_eq!(side.state, State::Detached);
    side.step(9, both);
    assert_eq!(side.mode, Some(Backend::Wired));
    assert_eq!(side.step(10, both).send, Some(1));
}

#[test]
fn a_reply_at_the_probe_deadline_waits_until_after_the_next_successful_send() {
    use link::{Handshake, Link, Signals, State};
    for delta in [99_999, 100_000, 100_001] {
        let mut side = Link::default();
        let cable = Signals {
            spi: true,
            can_send: true,
            ..Signals::default()
        };
        let reply = Signals {
            command: Some(2),
            ..cable
        };
        side.step(0, cable);
        let start = u64::from(u32::MAX) - 1;
        assert_eq!(side.step(start, cable).send, Some(1));
        assert_eq!(side.handshake, Handshake::Wait(start + 100_000));
        let now = start + delta;
        let mut result = side.step(now, reply);
        if delta >= 100_000 {
            assert!(!result.read);
            assert_eq!(side.handshake, Handshake::Probe);
            let blocked = side.step(
                now + 1,
                Signals {
                    can_send: false,
                    ..reply
                },
            );
            assert_eq!(blocked.send, Some(1));
            assert!(!blocked.read);
            assert_eq!(side.handshake, Handshake::Probe);
            assert_eq!(side.step(now + 2, reply).send, Some(1));
            result = side.step(now + 3, reply);
        }
        assert_eq!(result.callback, Some(2));
        assert_eq!(side.state, State::Connected);
    }
}

#[test]
fn losing_one_of_two_paths_preserves_the_chord_until_the_last_path_drops() {
    extern crate std;
    use dygma_protocol::{HAS_KEYS, Packet};
    use keyboard_engine::keyboard::{Keyboard, Output};
    for cable_first in [false, true] {
        for relay in [false, true] {
            for modifier_first in [false, true] {
                let mut hands = hands::Hands::default();
                let mut keyboard = Keyboard::default();
                let cable = if relay { [9, 10] } else { [1, 2] };
                let rf = [3, 4];
                let mut reports = std::vec::Vec::new();
                let mut scan = |h: &hands::Hands| {
                    keyboard.scan(&h.matrix(), |out| {
                        if let Output::Keyboard(bytes) = out {
                            reports.push([bytes[1], bytes[4]]);
                        }
                    });
                    core::mem::take(&mut reports)
                };
                for id in [3, 4, cable[0], cable[1]] {
                    hands.connected(id, relay);
                }
                for (id, rows) in [(3, [0, 2, 0, 0, 0]), (4, [0, 0, 1, 0, 0])] {
                    let packet = Packet {
                        command: HAS_KEYS,
                        device: id,
                        more: false,
                        payload: &rows,
                    };
                    assert_eq!(hands.keys(packet), Ok(true));
                    assert_eq!(hands.keys(packet), Ok(false));
                }
                assert_eq!(scan(&hands), [[32, 0], [32, 16]]);
                let (first, last) = if cable_first {
                    (cable, rf)
                } else {
                    (rf, cable)
                };
                let order = if modifier_first { [1, 0] } else { [0, 1] };
                for i in order {
                    assert_eq!(hands.disconnected(first[i]), [false; 2]);
                    assert!(scan(&hands).is_empty());
                }
                for i in order {
                    assert_eq!(hands.disconnected(last[i]), [i == 0, i == 1]);
                    let expected = if i == order[1] {
                        [0, 0]
                    } else if i == 1 {
                        [0, 16]
                    } else {
                        [32, 0]
                    };
                    assert_eq!(scan(&hands), [expected]);
                    assert_eq!(hands.disconnected(last[i]), [false; 2]);
                    assert!(scan(&hands).is_empty());
                }
            }
        }
    }
}

#[test]
fn rf_detach_preserves_an_alternate_path_and_never_touches_the_other_hand() {
    use dygma_protocol::{HAS_KEYS, Packet, Side};
    for side in [Side::Left, Side::Right] {
        let right = side == Side::Right;
        let other = if right { Side::Left } else { Side::Right };
        for path in [None, Some(1), Some(9)] {
            let mut hands = hands::Hands::default();
            let id = dygma_protocol::rf::side_device(side);
            hands.connected(id, false);
            let alternate = path.map(|device| device + u8::from(right));
            if let Some(device) = alternate {
                hands.connected(device, false);
            }
            for device in [3, 4] {
                hands
                    .keys(Packet {
                        command: HAS_KEYS,
                        device,
                        more: false,
                        payload: &[1; 5],
                    })
                    .unwrap();
            }
            assert_eq!(hands.detach_rf(side), alternate.is_none());
            assert!(!hands.detach_rf(side));
            assert_eq!(hands.preferred(side), alternate);
            assert_eq!(
                hands.rows(side),
                if alternate.is_none() { [0; 5] } else { [1; 5] }
            );
            assert_eq!(hands.rows(other), [1; 5]);
        }
    }
}
