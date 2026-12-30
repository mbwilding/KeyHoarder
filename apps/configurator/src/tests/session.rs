use super::*;

#[test]
fn keyboard_reads_show_progress_independently_and_clear_on_failure() {
    for size in [(320., 578.), (1360., 900.)] {
        let mut primary = connected();
        let key = format!("read-progress/{}", primary.id);
        primary.loading = true;
        primary.read_progress = (4, 10);
        let mut rt = sized(primary, size);
        assert!(rt.find(&key).is_some());
        change(&mut rt, |s| s.connect_failed("Disconnected".into()));
        assert!(rt.find(&key).is_none());
        assert_eq!(rt.state.read_progress, (0, 0));

        let mut manager = State::new();
        let mut session = State::new();
        session.link = Link::Connecting;
        let key = format!("read-progress/{}", session.id);
        manager.manager.others.push(session);
        let rt = sized(manager, size);
        assert!(rt.find(&key).is_some());
        assert!(rt.find("keyboard-empty").is_none());
    }
}

#[test]
fn connecting_reads_every_setting() {
    let s = connected();
    assert!(matches!(s.link, Link::Connected(_)));
    assert_eq!((s.page, s.pending, s.loading), (Page::Layout, 0, false));
    let (done, total) = s.read_progress;
    assert!(total > 0 && done == total);
    let kb = s.ready().unwrap();
    assert_eq!(kb.keys.len(), 800);
    assert_eq!((kb.key(0, 0), kb.key(2, 1)), (41, 0x3a));
    assert_eq!(kb.layout.unwrap().display_name, "Dygma Defy Wireless");
    assert_eq!(
        kb.fields.len(),
        keyboard_settings::Schema::for_board(kb.layout.unwrap())
            .fields()
            .len()
    );
    assert!(!kb.settings.caps_word.enabled);
    assert_eq!(kb.settings.tap_hold.hold_ms, 200);
    assert_eq!(kb.settings.chords.window_ms, 100);
    assert_eq!(kb.layer_names[..3], ["Base", "Navigation", "FKeys"]);
    assert_eq!(kb.layer_title(3), "Layer 4");
    assert_eq!(kb.keyscan, 15);
    assert_eq!(kb.active_layer, Some(0));
    assert!(kb.sides.is_some() && !kb.dirty);
    assert!(kb.macros.is_empty());
    assert_eq!(kb.multi_actions, keyboards::DYGMA_DEFY.multi_actions);
    assert!(kb.chords.is_empty());
}

#[test]
fn a_rejected_change_is_reported() {
    let mut s = connected();
    s.write(&config_protocol::Request::WriteMode { mode: 99 });
    let (tone, line) = s.notice.clone().unwrap();
    assert_eq!(tone, Tone::Bad);
    assert!(line.contains("OutOfRange"), "{line}");
    assert!(s.ready().is_some());
}

#[test]
fn reload_skips_only_an_unchanged_record() {
    let mut s = connected();
    let requests = |s: &State| {
        let Port::Sim(sim) = &s.port else {
            unreachable!()
        };
        sim.served
    };
    let first = requests(&s);
    let baseline = s.record().unwrap();
    s.reload();
    assert_eq!(baseline, s.record().unwrap());
    let cached = requests(&s) - first;
    s.begin_rename(0);
    s.ui.layer_name = rune::TextEdit::new("Scratch");
    s.rename_layer();
    let changed = s.record().unwrap();
    assert_ne!(changed, baseline);
    let before = requests(&s);
    s.reload();
    assert_eq!(requests(&s) - before, cached + 1);
    assert_eq!(changed, s.record().unwrap());
    assert!(s.ready().unwrap().dirty);
}

#[test]
fn voltage_hints_follow_each_side_in_the_header_details_and_battery_settings() {
    let mut rt = runtime(connected());
    let id = rt.state.id;
    let left = format!("side/{id}/Left half");
    let right = format!("side/{id}/Right half");
    let hint = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.help)
            .unwrap()
    };
    assert!(hint(&rt, "battery/0").ends_with("3.965 V"));
    assert!(hint(&rt, "battery/1").ends_with("3.924 V"));
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    change(&mut rt, |s| {
        s.device_event(protocol::Event::Voltage([4005, 3972]))
    });
    assert!(hint(&rt, &left).ends_with("4.005 V"));
    assert!(hint(&rt, &right).ends_with("3.972 V"));
    assert!(hint(&rt, "battery/1").ends_with("3.972 V"));
    click(&mut rt, "nav/Layout");
    open_details(&mut rt, id);
    assert!(hint(&rt, &left).ends_with("4.005 V"));
    assert!(hint(&rt, &right).ends_with("3.972 V"));
    change(&mut rt, |s| {
        s.route(id, |s| {
            let mut sides = s.ready().unwrap().sides.unwrap();
            sides[1].connected = false;
            s.device_event(protocol::Event::Telemetry(sides));
            s.device_event(protocol::Event::Voltage([0, 3972]));
            assert!(!s.ready().unwrap().dirty);
        })
    });
    assert!(!hint(&rt, &left).ends_with(" V"));
    assert!(!hint(&rt, &right).ends_with(" V"));
}

#[test]
fn battery_events_update_the_defy_without_reading_again() {
    let mut rt = runtime(connected());
    let Port::Sim(sim) = &rt.state.port else {
        unreachable!()
    };
    let before = sim.served;
    let reading = protocol::Battery {
        connected: true,
        level: Some(53),
        status: Some(1),
    };
    change(&mut rt, |s| {
        s.device_event(protocol::Event::Battery([reading; 2]))
    });
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.battery_sides().unwrap()[1].level, Some(53));
    assert!(!kb.dirty);
    let Port::Sim(sim) = &rt.state.port else {
        unreachable!()
    };
    assert_eq!(sim.served, before);
    click(&mut rt, "picker-tab/Wireless");
    assert!(rt.find("pick/code/54108").is_none());
    assert!(rt.find("pick/code/54109").is_some());
    for code in 54111..=54114 {
        assert!(rt.find(&format!("pick/code/{code}")).is_none());
    }
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    assert!(rt.find("battery-refresh").is_none());
    assert!(rt.find("battery/0").is_some() && rt.find("battery/1").is_some());
    for name in ["Left half", "Right half"] {
        assert!(rt.find(&format!("side/{}/{name}", rt.state.id)).is_some());
    }
}

#[test]
fn wired_defy_has_rgbw_lighting_without_wireless_controls_or_a_wireless_installer() {
    let mut rt = runtime(State::new());
    click(&mut rt, "add-virtual");
    choose_virtual(&mut rt, &keyboards::DYGMA_DEFY_WIRED);
    assert!(rt.find("editor-experimental").is_some());
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.layout, Some(&keyboards::DYGMA_DEFY_WIRED));
    assert!(kb.white());
    assert!(kb.sides.is_none());
    assert!(rt.find("picker-tab/Wireless").is_none());
    assert!(rt.find("battery/0").is_none());
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("prefs-tab/Battery").is_none());
    click(&mut rt, "prefs-tab/Lighting");
    for group in ["key", "underglow"] {
        assert!(
            rt.find(&format!("setting/lighting.wired.{group}_brightness"))
                .is_some()
        );
        assert!(
            rt.find(&format!("setting/lighting.wireless.{group}_brightness"))
                .is_none()
        );
    }
    click(&mut rt, "nav/Layout");
    click(&mut rt, "nav/Firmware");
    assert!(rt.find("flash-instructions").is_none());
    click(&mut rt, "accept-firmware-risk");
    assert!(rt.find("flash-instructions").is_some());
    click(&mut rt, "nav/Layout");
    click(&mut rt, "nav/Firmware");
    assert!(rt.find("flash-instructions").is_none());
    for button in [
        "firmware-choose",
        "firmware-hosted",
        "firmware-halves",
        "firmware-dfu",
    ] {
        assert!(rt.find(button).is_none(), "{button}");
    }
    for bytes in [firmware_image(9000), scanner_image()] {
        rt.state.take_firmware("wireless.bin".into(), Ok(bytes));
        assert!(rt.state.firmware.is_none());
        assert!(!rt.state.can_flash());
    }
}

#[test]
fn wired_defy_hid_session_edits_and_saves_only_the_expected_model() {
    use crate::device::{Found, native::Worker, sim::Sim};
    let usb = (0x35ef, 0x0010);
    let wired = keyboards::find_usb(usb).unwrap();
    assert_eq!(wired, &keyboards::DYGMA_DEFY_WIRED);
    for board in [wired, &keyboards::DYGMA_DEFY] {
        let mut state = State::new();
        state.device = Some(Found {
            name: wired.name.into(),
            bluetooth: false,
            path: "test".into(),
            id: Some(usb),
        });
        let (worker, queue) = Worker::queued();
        let mut sim = Sim::new(board);
        let mut drain = |state: &mut State| {
            while let Ok(job) = queue.try_recv() {
                (job.then)(state, sim.exchange(&job.message));
            }
        };
        state.opened(Port::Native(worker), wired.name.into());
        drain(&mut state);
        if board != wired {
            assert!(matches!(state.link, Link::Failed(_)));
            assert!(state.ready().is_none());
            assert_eq!(sim.served, 1);
            continue;
        }
        assert_eq!(state.connection_label(), "USB");
        assert_eq!(state.ready().unwrap().layout, Some(wired));
        state.set_key(0, 17, 4);
        drain(&mut state);
        state.save();
        drain(&mut state);
        state.reload();
        drain(&mut state);
        let kb = state.ready().unwrap();
        assert_eq!(kb.key(0, 17), 4);
        assert!(!kb.dirty);
        assert_eq!(sim.saves, 1);
    }
}

#[test]
fn voyager_never_requests_or_displays_batteries() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    s.device_event(protocol::Event::Battery(
        [protocol::Battery {
            connected: true,
            level: Some(45),
            status: None,
        }; 2],
    ));
    assert!(s.ready().unwrap().sides.is_none());
    let mut rt = runtime(s);
    assert!(rt.find("link-status").is_some());
    assert!(rt.find("picker-tab/Wireless").is_none());
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("prefs-tab/Battery").is_none());
    assert!(rt.find("battery-refresh").is_none());
    click(&mut rt, "prefs-tab/Lighting");
    assert!(
        rt.find("setting/lighting.wireless.key_brightness")
            .is_none()
    );
    assert!(
        rt.find("setting/lighting.wired.underglow_brightness")
            .is_none()
    );
    assert!(rt.find("setting/lighting.wired.key_brightness").is_some());
}

#[test]
fn a_required_battery_subscription_cannot_be_rejected_silently() {
    const MISMATCH: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            battery: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = State::new();
    state.connect_virtual(&MISMATCH);
    assert!(matches!(state.link, Link::Failed(ref reason) if reason.contains("Unsupported")));
    assert!(state.ready().is_none());
    assert_eq!(state.pending, 0);
}

#[test]
fn a_radio_does_not_imply_a_battery() {
    const RADIO: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            battery: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = connected();
    state.kb.as_mut().unwrap().layout = Some(&RADIO);
    let mut rt = runtime(state);
    assert!(rt.find("link-status").is_some());
    click(&mut rt, "picker-tab/Wireless");
    assert!(rt.find("pick/code/54108").is_none());
    assert!(rt.find("pick/code/54109").is_some());
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("prefs-tab/Radio").is_none());
    assert!(rt.find("battery-refresh").is_none());
    assert!(rt.find("setting/power.battery_saving_mode").is_none());
    assert!(rt.find("setting/rf.transmit_power/2").is_none());
}

#[test]
fn single_battery_uses_one_unlabelled_percentage_and_one_card() {
    const SINGLE: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            split: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = connected();
    state.kb.as_mut().unwrap().layout = Some(&SINGLE);
    let mut rt = sized(state, (1360.0, 2000.0));
    let readings = rt.state.ready().unwrap().battery_sides().unwrap();
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].level, Some(86));
    let first = protocol::Battery {
        connected: true,
        level: Some(39),
        status: None,
    };
    change(&mut rt, |s| {
        s.device_event(protocol::Event::Battery([
            first,
            protocol::Battery {
                level: Some(99),
                ..first
            },
        ]))
    });
    assert_eq!(
        rt.state.ready().unwrap().battery_sides().unwrap()[0].level,
        Some(39)
    );
    assert!(rt.find("battery/0").is_some() && rt.find("battery/1").is_none());
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    let id = rt.state.id;
    let check_card = |rt: &Runtime<State>| {
        assert!(rt.find(&format!("side/{id}/Keyboard")).is_some());
        for name in ["Left half", "Right half"] {
            assert!(rt.find(&format!("side/{id}/{name}")).is_none());
        }
        assert!(rt.find("battery-refresh").is_none());
    };
    check_card(&rt);
    click(&mut rt, "nav/Layout");
    open_details(&mut rt, id);
    check_card(&rt);
}

#[test]
fn corne_bluetooth_allows_more_time_for_handshake_and_settings() {
    use crate::device::{Found, native::Worker, sim::Sim};
    let board = &keyboards::FOOSTAN_CORNE_MINI_36;
    for (bluetooth, timeouts) in [(false, [400, 2000, 12_000]), (true, [6000, 6000, 36_000])] {
        let mut state = State::new();
        state.device = Some(Found {
            name: board.name.into(),
            bluetooth,
            path: "test".into(),
            id: None,
        });
        let (worker, queue) = Worker::queued();
        let mut sim = Sim::new(board);
        state.opened(Port::Native(worker), board.name.into());
        for (request, timeout) in [Request::Describe, Request::Snapshot, Request::ReadRecord]
            .into_iter()
            .zip(timeouts)
        {
            let job = queue.try_recv().unwrap();
            assert_eq!(protocol::decode(&job.message), Some(request));
            assert_eq!(job.timeout_ms, timeout);
            if request != Request::ReadRecord {
                (job.then)(&mut state, sim.exchange(&job.message));
            }
        }
    }
}

#[test]
fn only_the_opening_handshake_retries_a_missed_reply() {
    let (worker, queue) = crate::device::native::Worker::queued();
    let mut state = State::new();
    state.opened(Port::Native(worker), "Test keyboard".into());
    for _ in 0..2 {
        let job = queue.try_recv().unwrap();
        assert_eq!(protocol::decode(&job.message), Some(Request::Describe));
        (job.then)(&mut state, Err("Lost report".into()));
    }
    assert!(matches!(state.link, Link::Failed(_)));
    assert_eq!(state.pending, 0);
    assert!(queue.try_recv().is_err());

    let (worker, queue) = crate::device::native::Worker::queued();
    let mut state = connected();
    state.port = Port::Native(worker);
    state.set_setting(Field::WiredKeys, 42);
    let job = queue.try_recv().unwrap();
    (job.then)(&mut state, Err("Lost report".into()));
    assert!(state.ready().unwrap().dirty);
    assert!(queue.try_recv().is_err());
}

#[test]
fn telemetry_negotiates_once_and_only_falls_back_on_old_firmware() {
    use protocol::Reason;
    for (reason, fallback, loaded) in [
        (None, false, true),
        (Some(Reason::Unsupported), true, true),
        (Some(Reason::Malformed), true, true),
        (Some(Reason::Busy), false, false),
    ] {
        let (worker, queue) = crate::device::native::Worker::queued();
        let mut sim = crate::device::sim::Sim::default();
        let mut state = State::new();
        state.opened(Port::Native(worker), "Test keyboard".into());
        let mut requests = [0; 3];
        while let Ok(job) = queue.try_recv() {
            match protocol::decode::<Request>(&job.message).unwrap() {
                Request::WatchTelemetry { on: true } => {
                    requests[0] += 1;
                    if let Some(reason) = reason {
                        let mut buf = [0; 8];
                        let bytes =
                            protocol::encode(&Response::Rejected(reason), &mut buf).unwrap();
                        (job.then)(&mut state, Ok(bytes.to_vec()));
                        continue;
                    }
                }
                Request::WatchBattery { on: true } => requests[1] += 1,
                Request::Telemetry => requests[2] += 1,
                _ => {}
            }
            (job.then)(&mut state, sim.exchange(&job.message));
        }
        assert_eq!(requests, [1, u8::from(fallback), u8::from(loaded)]);
        assert_eq!(state.ready().and_then(|kb| kb.sides).is_some(), loaded);
        assert_eq!(state.pending, 0);
    }
}

#[test]
fn brightness_drags_send_the_first_and_latest_value_without_backlog() {
    for field in [
        Field::WiredKeys,
        Field::WiredUnderglow,
        Field::WirelessKeys,
        Field::WirelessUnderglow,
    ] {
        let mut state = connected();
        let (worker, queue) = crate::device::native::Worker::queued();
        let Port::Sim(mut sim) = std::mem::replace(&mut state.port, Port::Native(worker)) else {
            unreachable!()
        };
        let index = state
            .ready()
            .unwrap()
            .fields
            .iter()
            .position(|f| *f == Some(field))
            .unwrap() as u16;
        for value in 11..=150 {
            state.set_setting(field, value);
            assert_eq!(state.pending, 1);
            assert_eq!(field.get(&state.ready().unwrap().settings), value);
        }
        for value in [11, 150] {
            let job = queue.try_recv().unwrap();
            assert_eq!(
                protocol::decode(&job.message),
                Some(Request::WriteScalar { index, value })
            );
            assert!(queue.try_recv().is_err());
            (job.then)(&mut state, sim.exchange(&job.message));
        }
        assert_eq!(state.pending, 0);
        assert_eq!(sim.saves, 0);
        state.port = Port::Sim(sim);
        state.reload();
        assert_eq!(field.get(&state.ready().unwrap().settings), 150);
    }
}

#[test]
fn a_final_brightness_change_precedes_save_discard_and_reload() {
    for (action, saved, discarded) in [
        (State::save as fn(&mut State), true, false),
        (State::discard, false, true),
        (State::reload, false, false),
    ] {
        let mut state = connected();
        let baseline = state.record().unwrap();
        let (worker, queue) = crate::device::native::Worker::queued();
        let Port::Sim(mut sim) = std::mem::replace(&mut state.port, Port::Native(worker)) else {
            unreachable!()
        };
        for value in [22, 53, 95] {
            state.set_setting(Field::WiredKeys, value);
        }
        state.set_setting(Field::WirelessUnderglow, 44);
        state.set_setting(Field::WirelessUnderglow, 46);
        let edited = state.record().unwrap();
        action(&mut state);
        while let Ok(job) = queue.try_recv() {
            (job.then)(&mut state, sim.exchange(&job.message));
        }
        assert_eq!(state.pending, 0);
        assert_eq!(state.ready().unwrap().dirty, !(discarded || saved));
        assert_eq!(sim.saves, usize::from(saved));
        state.port = Port::Sim(sim);
        state.reload();
        assert_eq!(
            state.record().unwrap(),
            if discarded { baseline } else { edited }
        );
    }
}

#[test]
fn an_rf_board_needs_bluetooth_to_offer_the_device_menu() {
    const RF_ONLY: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            bluetooth: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = connected();
    state.kb.as_mut().unwrap().layout = Some(&RF_ONLY);
    let mut rt = runtime(state);
    assert!(rt.find("picker-tab/Wireless").is_none());
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("prefs-tab/Battery").is_some());
    click(&mut rt, "prefs-tab/Lighting");
    assert!(rt.find("section/Wireless").is_some());
}

#[test]
fn imported_battery_shortcuts_keep_their_code_and_explain_the_inactive_action() {
    let mut state = connected();
    state.set_key(0, 17, kc::BATTERY[0].code);
    state.reload();
    let code = state.ready().unwrap().key(0, 17);
    assert_eq!(code, 54108);
    assert!(kc::action_label(code).contains("inactive"));
    assert_eq!(kc::name(code), "Battery shortcut inactive.");
}
#[test]
fn legacy_link_reads_follow_events_and_discard_superseded_replies() {
    use protocol::{Battery, Event, Reason, Side};
    let (worker, queue) = crate::device::native::Worker::queued();
    let mut sim = crate::device::sim::Sim::default();
    let mut state = State::new();
    state.opened(Port::Native(worker), "Legacy keyboard".into());
    let encode = |r| protocol::encode(&r, &mut [0; 128]).unwrap().to_vec();
    while let Ok(job) = queue.try_recv() {
        let reply = if matches!(
            protocol::decode(&job.message),
            Some(Request::WatchTelemetry { on: true })
        ) {
            Ok(encode(Response::Rejected(Reason::Unsupported)))
        } else {
            sim.exchange(&job.message)
        };
        (job.then)(&mut state, reply);
    }
    let next = || {
        let job = queue.try_recv().unwrap();
        assert_eq!(protocol::decode(&job.message), Some(Request::Telemetry));
        assert!(queue.try_recv().is_err());
        job
    };
    let connected = Battery {
        connected: true,
        level: Some(62),
        status: Some(0),
    };
    let offline = Battery {
        connected: false,
        level: None,
        status: None,
    };
    state.toggle_keyboards();
    let session = &mut state;
    let initial = next();
    session.device_event(Event::Battery([offline, connected]));
    session.device_event(Event::Battery([connected, connected]));
    assert!(queue.try_recv().is_err());
    (initial.then)(
        session,
        Ok(encode(Response::Telemetry([Side::default(); 2]))),
    );
    let sides = || {
        [1, 4].map(|device| Side {
            device,
            connected: true,
            level: Some(62),
            status: Some(0),
            version: None,
        })
    };
    assert!(session.ready().unwrap().sides.unwrap()[0].connected);
    (next().then)(session, Ok(encode(Response::Telemetry(sides()))));
    assert_eq!(session.ready().unwrap().sides, Some(sides()));
    session.device_event(Event::Battery([offline, connected]));
    (next().then)(session, Err("Interrupted".into()));
    assert_eq!(session.ready().unwrap().sides.unwrap()[0], Side::default());
    session.device_event(Event::Battery([connected, connected]));
    let mut swapped = sides();
    swapped[0].device = 3;
    swapped[1].device = 2;
    (next().then)(session, Ok(encode(Response::Telemetry(swapped))));
    assert_eq!(session.ready().unwrap().sides, Some(swapped));
    assert_eq!(session.pending, 0);
    assert!(!session.ready().unwrap().dirty);
    assert!(queue.try_recv().is_err());
    let id = session.id;
    let mut rt = runtime(state);
    click(&mut rt, &format!("details/{id}"));
    click(&mut rt, &format!("refresh-links/{id}"));
    let session = &mut rt.state;
    (next().then)(session, Ok(encode(Response::Telemetry(sides()))));
    assert_eq!(session.ready().unwrap().sides, Some(sides()));
    assert!(queue.try_recv().is_err());
}

#[test]
fn corne_battery_levels_are_visible_without_sleep_settings() {
    let mut state = State::new();
    state.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    let mut rt = runtime(state);
    assert!(rt.find("battery-status").is_some());
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    assert!(rt.find("setting/power.battery_saving_mode").is_none());
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.battery_sides().unwrap().len(), 2);
    assert_eq!(kb.millivolts, [3965, 3924]);
}

#[test]
fn catalogue_extension_resolves_usb_candidates_by_description() {
    use crate::device::{Found, native::Worker, sim::Sim};
    for board in keyboards::ALL.iter().filter(|b| !b.firmware.is_empty()) {
        let usb = (board.usb_vendor, board.usb_product);
        let mut state = State::new();
        state.device = Some(Found {
            name: "HID".into(),
            bluetooth: false,
            path: "test".into(),
            id: Some(usb),
        });
        let (worker, queue) = Worker::queued();
        let mut sim = Sim::new(board);
        state.opened(Port::Native(worker), "HID".into());
        while let Ok(job) = queue.try_recv() {
            (job.then)(&mut state, sim.exchange(&job.message));
        }
        assert_eq!(state.ready().unwrap().layout, Some(board));
    }
}

#[test]
fn unknown_description_cannot_load_or_back_up_default_settings() {
    use crate::device::{native::Worker, sim::Sim};
    let mut state = State::new();
    let (worker, queue) = Worker::queued();
    state.opened(Port::Native(worker), "Unidentified".into());
    let job = queue.try_recv().unwrap();
    let reply = Sim::default().exchange(&job.message).unwrap();
    let Some(Response::Description(mut description)) = protocol::decode(&reply) else {
        panic!("Expected the description request first");
    };
    description.vendor = "";
    let mut bytes = [0; MAX_MESSAGE];
    let reply = protocol::encode(&Response::Description(description), &mut bytes).unwrap();
    (job.then)(&mut state, Ok(reply.to_vec()));
    assert!(matches!(state.link, Link::Failed(_)));
    assert!(state.ready().is_none());
    assert!(state.record().is_err());
    assert!(queue.try_recv().is_err());
}
