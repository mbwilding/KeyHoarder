use super::*;
use dygma_split_link::ScanMatrix;

fn board() -> Signals {
    Signals {
        wireless_board: true,
        vbus: Some(false),
        connectors: [true, false],
        battery_status: [0, 4],
        ..Signals::default()
    }
}

fn start(force: bool) -> Selector {
    Selector::new(force)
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
fn usb_ready_starts_rf_once_without_waiting_for_the_stock_check() {
    let mut model = start(false);
    advance(&mut model, 0, board(), 2);
    assert_eq!(model.step_with_events(15, board()), Effects::default());
    assert!(!model.host);
    let mut signals = Signals {
        usb_ready: true,
        ..board()
    };
    assert_eq!(model.step_with_events(16, signals), Effects::default());
    assert!(model.host);
    assert_eq!(model.last_check, 16);
    let ready = model.step_with_events(17, signals);
    assert_eq!(ready.notify_host, Some(true));
    assert_eq!(ready.action, Some(Action::StartRf));
    signals.rf_started = true;
    for now in 18..=300 {
        assert_eq!(model.step_with_events(now, signals), Effects::default());
    }
    assert_eq!(model.last_check, 266);
}

#[test]
fn pairing_and_bluetooth_keep_the_stock_usb_deadline() {
    for (force, ble, pairing_pressed) in [
        (true, Ble::Off, false),
        (false, Ble::Advertising, false),
        (false, Ble::Connected, false),
        (false, Ble::Off, true),
    ] {
        let mut model = start(force);
        let signals = Signals {
            usb_ready: true,
            ble,
            pairing_pressed,
            ..board()
        };
        for now in 0..250 {
            model.step_with_events(now, signals);
            assert!(!model.host);
        }
        model.step_with_events(250, signals);
        assert!(model.host);
    }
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
                for (id, rows) in [(3, [0, 2, 0, 0, 0]), (4, [0, 0, 0, 1, 0])] {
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

#[test]
fn late_handover_only_suppresses_continuously_held_positions() {
    use dygma_protocol::{Error, HAS_KEYS, Packet, Side, rf};

    for side in [Side::Left, Side::Right] {
        let mut hands = hands::Hands::default();
        let mut released = [3, 0, 0, 0, 128];
        let packet = Packet {
            device: rf::side_device(side),
            command: HAS_KEYS,
            more: false,
            payload: &[0; 4],
        };
        assert_eq!(
            hands.keys_after_handover(packet, &mut released),
            Err(Error::InvalidLength)
        );
        for (rows, expected) in [
            ([7, 0, 0, 0, 128], [4, 0, 0, 0, 0]),
            ([6, 0, 0, 0, 0], [4, 0, 0, 0, 0]),
            ([7, 0, 0, 0, 128], [5, 0, 0, 0, 128]),
            ([0; 5], [0; 5]),
            ([3, 0, 0, 0, 128], [3, 0, 0, 0, 128]),
        ] {
            hands
                .keys_after_handover(
                    Packet {
                        payload: &rows,
                        ..packet
                    },
                    &mut released,
                )
                .unwrap();
            assert_eq!(hands.rows(side), expected);
        }
    }
}

#[test]
fn a_valid_dock_retries_immediately_after_a_connector_or_power_change() {
    for connectors in [[false, false], [true, true], [true, false], [false, true]] {
        for battery_status in [[0, 0], [1, 0], [2, 0], [0, 1], [0, 2]] {
            let initial = Signals {
                connectors,
                battery_status,
                ..board()
            };
            if connectors[0] != connectors[1] && battery_status == [0, 0] {
                continue;
            }
            for dock in [[true, false], [false, true]] {
                let mut model = start(false);
                for _ in 0..7 {
                    assert_eq!(model.step_with_events(501, initial).action, None);
                }
                assert_eq!(model.phase(), Phase::CheckUsb);
                let mut signals = Signals {
                    connectors: dock,
                    ..board()
                };
                assert_eq!(model.step_with_events(502, signals).action, None);
                assert_eq!(
                    model.step_with_events(503, signals).action,
                    Some(Action::StartBleAndClearForce)
                );
                signals.ble = Ble::Advertising;
                for _ in 0..5 {
                    assert_eq!(model.step_with_events(1001, signals).action, None);
                }
                assert!(model.host);
            }
        }
    }
}

#[test]
fn a_late_usb_host_takes_priority_over_automatic_bluetooth() {
    for turns in 3..=6 {
        let mut model = start(false);
        for _ in 0..turns {
            assert_eq!(model.step_with_events(501, board()).action, None);
        }
        let signals = Signals {
            usb_ready: true,
            ..board()
        };
        assert_eq!(model.step_with_events(502, signals).action, None);
        let usb = model.step_with_events(503, signals);
        assert_eq!(usb.action, Some(Action::StartRf));
        assert_eq!(usb.notify_host, Some(true));
    }
}

#[test]
fn losing_usb_before_rf_start_cancels_the_pending_request() {
    let mut model = start(false);
    let usb = Signals {
        usb_ready: true,
        ..board()
    };
    for _ in 0..3 {
        assert_eq!(model.step_with_events(501, usb).action, None);
    }
    assert_eq!(model.phase(), Phase::Notify);
    let unplugged = model.step_with_events(502, board());
    assert_eq!(unplugged.action, None);
    assert_eq!(unplugged.notify_host, None);
    assert!(!model.host);
    for _ in 0..3 {
        assert_eq!(model.step_with_events(502, board()).action, None);
    }
    assert_eq!(
        model.step_with_events(502, board()).action,
        Some(Action::StartBleAndClearForce)
    );
}

#[test]
fn automatic_bluetooth_rechecks_the_dock_before_starting() {
    for changed in [
        Signals {
            vbus: None,
            ..board()
        },
        Signals {
            vbus: Some(true),
            ..board()
        },
        Signals {
            connectors: [false; 2],
            ..board()
        },
        Signals {
            connectors: [true; 2],
            ..board()
        },
        Signals {
            battery_status: [0, 2],
            ..board()
        },
        Signals {
            ble: Ble::Advertising,
            ..board()
        },
        Signals {
            rf_started: true,
            ..board()
        },
        Signals {
            wireless_board: false,
            ..board()
        },
    ] {
        let mut model = start(false);
        for _ in 0..6 {
            assert_eq!(model.step_with_events(501, board()).action, None);
        }
        assert_eq!(model.phase(), Phase::InitialiseBle);
        for _ in 0..7 {
            assert_eq!(model.step_with_events(751, changed).action, None);
        }
    }
}

#[test]
fn a_running_radio_requires_a_stable_unpowered_dock_then_a_single_reset() {
    for connectors in [[true, false], [false, true]] {
        let dock = Signals {
            connectors,
            vbus: Some(false),
            rf_started: true,
            ..board()
        };
        for cancel in [
            Signals { vbus: None, ..dock },
            Signals {
                vbus: Some(true),
                ..dock
            },
            Signals {
                usb_ready: true,
                ..dock
            },
            Signals {
                connectors: [false; 2],
                ..dock
            },
            Signals {
                connectors: [true; 2],
                ..dock
            },
            Signals {
                connectors: [connectors[1], connectors[0]],
                ..dock
            },
            Signals {
                battery_status: [1, 4],
                ..dock
            },
            Signals {
                battery_status: [0, 2],
                ..dock
            },
        ] {
            let mut model = start(false);
            let base = u32::MAX - 250;
            for (elapsed, signals) in [(0, dock), (499, cancel), (500, dock), (999, dock)] {
                assert_eq!(
                    model
                        .step_with_events(base.wrapping_add(elapsed), signals)
                        .action,
                    None
                );
            }
            assert_eq!(
                model.step_with_events(base.wrapping_add(1000), dock).action,
                Some(Action::Reset)
            );
            for now in 750..1400 {
                assert_eq!(model.step_with_events(now, dock).action, None);
            }
            let mut boot = start(false);
            let signals = Signals {
                rf_started: false,
                ..dock
            };
            for _ in 0..6 {
                assert_eq!(boot.step_with_events(501, signals).action, None);
            }
            assert_eq!(
                boot.step_with_events(501, signals).action,
                Some(Action::StartBleAndClearForce)
            );
        }
    }
}

#[test]
fn usb_suspend_never_selects_the_dock_and_force_cannot_start_ble_over_rf() {
    for rf_started in [false, true] {
        let usb = Signals {
            vbus: Some(true),
            rf_started,
            ..board()
        };
        let mut model = start(false);
        for now in 0..2000 {
            assert_eq!(model.step_with_events(now, usb).action, None);
        }
    }
    let mut model = start(true);
    let rf = Signals {
        rf_started: true,
        ..board()
    };
    assert_eq!(model.step_with_events(0, rf).action, Some(Action::Reset));
    assert_eq!(model.step_with_events(1, rf).action, None);
}

#[test]
fn cold_boot_waits_for_confirmed_power_loss_and_one_docked_half() {
    for vbus in [None, Some(false), Some(true)] {
        for connectors in [[false, false], [true, false], [false, true], [true, true]] {
            for left in 0..=4 {
                for right in 0..=4 {
                    let signals = Signals {
                        vbus,
                        connectors,
                        battery_status: [left, right],
                        ..board()
                    };
                    let eligible = vbus == Some(false)
                        && connectors[0] != connectors[1]
                        && ![left, right].iter().any(|s| matches!(s, 1 | 2));
                    let mut model = start(false);
                    assert!(!signals.automatic_ble_after(500));
                    assert_eq!(signals.automatic_ble_after(501), eligible);
                    let mut started = false;
                    for now in 0..1500 {
                        let ble = if started { Ble::Advertising } else { Ble::Off };
                        if let Some(action) = model
                            .step_with_events(now, Signals { ble, ..signals })
                            .action
                        {
                            assert_eq!(action, Action::StartBleAndClearForce);
                            assert!(!started && now > 500);
                            started = true;
                        }
                    }
                    assert_eq!(started, eligible, "{vbus:?} {connectors:?} {left} {right}");
                }
            }
        }
    }
}
