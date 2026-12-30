use super::*;

#[test]
fn details_can_inspect_either_keyboard_without_switching() {
    let mut s = connected();
    let defy = s.id;
    s.add_virtual(&keyboards::ZSA_MOONLANDER);
    let moonlander = s.id;
    let mut rt = sized(s, (1024., 700.));
    let before = rt.presented("keyboard").unwrap().0;
    for id in [defy, moonlander] {
        open_details(&mut rt, id);
        assert!(rt.find(&format!("reload/{id}")).is_some());
        assert!(rt.find(&format!("disconnect/{id}")).is_some());
        assert_eq!(rt.state.id, moonlander);
        assert_eq!(rt.presented("keyboard").unwrap().0, before);
        press(&mut rt, rune::Key::Escape, Default::default());
        assert!(rt.find("dialog").is_none());
    }
}

#[test]
fn removing_the_last_virtual_keyboard_offers_setup() {
    let mut rt = runtime(connected());
    let id = rt.state.id;
    open_details(&mut rt, id);
    click(&mut rt, &format!("disconnect/{id}"));
    assert_eq!(rt.state.sessions().count(), 0);
    assert!(rt.find("keyboard-empty").is_some());
    assert_eq!(rt.state.link, Link::Idle);
    assert!(rt.state.kb.is_none() && !rt.state.port.is_open());
    rt.state.set_key(0, 0, 4);
    rt.state.save();
    assert!(!rt.state.saving);
}

#[test]
fn setup_and_the_virtual_chooser_fill_the_available_width() {
    for width in [320., 412., 1024., 1904.] {
        let mut state = State::new();
        state.scanned(vec![crate::device::Found {
            bluetooth: false,
            name: "Dygma Defy".into(),
            path: "/dev/hidraw9".into(),
            id: Some((
                keyboards::DYGMA_DEFY.usb_vendor,
                keyboards::DYGMA_DEFY.usb_product,
            )),
        }]);
        let mut rt = sized(state, (width, 700.));
        let [x, _, w, _] = rt.presented("connect-found/0").unwrap().0;
        let [_, _, available, _] = rt.presented("page-body").unwrap().0;
        assert!((x + w / 2. - width / 2.).abs() < 1.);
        assert!((available - crate::ui::components::controls::GUTTER - w).abs() < 1.);
        assert!(rt.find("virtual/dygma/defy").is_none());
        click(&mut rt, "add-virtual");
        assert!(rt.find("connect-found/0").is_none());
        for key in ["model-search", "brand/dygma"] {
            let [left, _, span, _] = rt.presented(key).unwrap().0;
            assert_eq!((x, w), (left, span), "{key} at {width}");
        }
        for board in keyboards::ALL {
            assert!(rt.find(&format!("brand/{}", board.vendor)).is_some());
        }
        let last = keyboards::ALL.last().unwrap();
        choose_virtual(&mut rt, last);
        assert_eq!(rt.state.page, Page::Layout);
        assert_eq!(rt.state.ready().unwrap().layout, Some(last));
    }
}

#[test]
fn keyboard_menu_keeps_previews_and_actions_inside_the_window() {
    for size in [
        (320., 640.),
        (390., 760.),
        (720., 390.),
        (1024., 600.),
        (1360., 900.),
    ] {
        let mut s = connected();
        s.add_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
        let mut rt = sized(s, size);
        let board = rt.presented("keyboard").unwrap().0;
        open_keyboards(&mut rt);
        let [x, y, w, h] = rt.presented("keyboard-menu").unwrap().0;
        assert!(
            x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
            "{size:?} {x} {y} {w} {h}"
        );
        for key in ["add-virtual", "install-firmware"] {
            let [left, top, width, height] = rt.presented(key).unwrap().0;
            assert!(
                left >= x && left + width <= x + w + 1. && top + height <= y + h + 1.,
                "{size:?} {key}"
            );
        }
        for session in rt.state.sessions() {
            let key = format!("keyboard-preview/{}", session.id);
            let [_, _, width, height] = rt.presented(&key).unwrap().0;
            let layout = session.ready().unwrap().layout.unwrap();
            assert!((width / height - layout.width / layout.height).abs() < 0.01);
        }
        press(&mut rt, rune::Key::Escape, Default::default());
        assert!(rt.find("keyboard-menu").is_none());
        assert_eq!(rt.presented("keyboard").unwrap().0, board);
    }
}

#[test]
fn model_search_matches_brand_and_model_and_resets() {
    let mut rt = runtime(State::new());
    click(&mut rt, "add-virtual");
    click(&mut rt, "model-search");
    rt.paste("zSa");
    settle(&mut rt);
    assert!(rt.find("virtual/zsa/voyager-classic").is_some());
    assert!(rt.find("virtual/zsa/moonlander").is_some());
    assert!(rt.find("virtual/dygma/defy").is_none());
    rt.paste(" moon");
    settle(&mut rt);
    assert!(rt.find("virtual/zsa/voyager-classic").is_none());
    assert!(rt.find("virtual/zsa/moonlander").is_some());
    rt.paste("xyz");
    settle(&mut rt);
    assert!(rt.find("model-empty").is_some());
    click(&mut rt, "virtual-back");
    click(&mut rt, "add-virtual");
    assert!(rt.find("brand/foostan").is_some());
    click(&mut rt, "model-search");
    rt.paste("corne");
    settle(&mut rt);
    click(&mut rt, "virtual/foostan/corne-mini-36");
    assert_eq!(
        rt.state.ready().unwrap().layout,
        Some(&keyboards::FOOSTAN_CORNE_MINI_36)
    );
}

#[test]
fn firmware_search_includes_only_installable_models_and_keeps_the_filter_on_back() {
    let mut rt = runtime(State::new());
    click(&mut rt, "nav/Firmware");
    assert!(rt.find("brand/foostan").is_some());
    click(&mut rt, "model-search");
    rt.paste("defy wired");
    settle(&mut rt);
    let wired = "stock-dygma-defy-wired-neuron";
    assert!(rt.find("stock-dygma-defy-neuron-wireless").is_none());
    click(&mut rt, wired);
    click(&mut rt, "stock-back");
    assert!(rt.find(wired).is_some());
    click(&mut rt, "stock-back");
    click(&mut rt, "add-virtual");
    assert!(rt.find("brand/foostan").is_some());
}

#[test]
fn hotplug_keeps_virtual_selection_and_open_sessions_intact() {
    let mut rt = runtime(State::new());
    let found = crate::device::Found {
        bluetooth: false,
        name: "Dygma Defy".into(),
        path: "/dev/hidraw9".into(),
        id: None,
    };
    click(&mut rt, "add-virtual");
    change(&mut rt, |s| s.discovery_changed(vec![found.clone()], true));
    assert!(rt.find("brand/dygma").is_some());
    click(&mut rt, "virtual-back");
    assert!(rt.find("connect-found/0").is_some());
    change(&mut rt, |s| s.discovery_changed(vec![], false));
    assert!(rt.find("connect-found/0").is_none());
    change(&mut rt, State::connect_demo);
    change(&mut rt, |s| s.discovery_changed(vec![found], true));
    assert!(matches!(rt.state.port, Port::Sim(_)));
    assert_eq!(rt.state.page, Page::Layout);
}

#[test]
fn several_keyboards_are_offered_by_name() {
    use crate::device::native::Found;
    let mut rt = runtime(State::new());
    let found = |name: &str, path: &str| Found {
        bluetooth: false,
        path: path.into(),
        name: name.into(),
        id: None,
    };
    let both = vec![
        found("Dygma Defy", "/dev/hidraw9"),
        found("ZSA Voyager Classic", "/dev/hidraw11"),
    ];
    change(&mut rt, |s| {
        s.scanned(both);
    });
    assert!(!rt.state.port.is_open());
    assert!(rt.find("connect-found/0").is_some() && rt.find("connect-found/1").is_some());
    change(&mut rt, |s| s.scanned(Vec::new()));
    assert!(matches!(rt.state.link, Link::Idle));
    assert!(rt.find("keyboard-empty").is_some());
    assert!(rt.find("connect-found/0").is_none());
}

#[test]
fn light_keyboard_selector_and_details_highlight_actions_on_hover() {
    fn fill(rt: &Runtime<State>, key: &str) -> Option<rune::Color> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .effective_fill
    }
    fn hovered(rt: &mut Runtime<State>, key: &str) -> Option<rune::Color> {
        let before = fill(rt, key);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        settle(rt);
        let after = fill(rt, key);
        assert_ne!(before, after, "{key}");
        rt.pointer_move(2., 2.);
        settle(rt);
        assert_eq!(fill(rt, key), before);
        after
    }
    let mut s = connected();
    s.manager.appearance = crate::ui::theme::Theme::Light;
    let other = format!("switch/{}", s.id);
    s.add_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    let active = format!("switch/{}", s.id);
    let mut rt = runtime(s);
    hovered(&mut rt, "keyboard-select");
    click(&mut rt, "keyboard-select");
    let selected = fill(&rt, &active);
    assert_ne!(hovered(&mut rt, &other), selected);
    hovered(&mut rt, &active);
    let id = rt.state.id;
    let p = rt.state.manager.appearance.palette(true);
    hovered(&mut rt, "add-virtual");
    click(&mut rt, &format!("details/{id}"));
    assert_eq!(
        hovered(&mut rt, &format!("disconnect/{id}")),
        Some(p.bad.alpha(0.09))
    );
    hovered(&mut rt, &format!("reload/{id}"));
    click(&mut rt, "close-details");
    assert_eq!(rt.state.page, Page::Layout);
}

#[test]
fn update_badges_open_the_right_keyboard_and_preserve_other_edits() {
    let mut s = connected();
    let a = s.id;
    s.kb.as_mut().unwrap().firmware_status =
        crate::app::FirmwareStatus::compare("0.1.9", "0.1.10".parse().unwrap());
    s.add_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    let b = s.id;
    s.set_key(0, 17, 4);
    let mut rt = runtime(s);
    assert!(rt.find("firmware-badge").is_none());
    open_keyboards(&mut rt);
    assert!(rt.find(&format!("session-update/{b}")).is_none());
    click(&mut rt, &format!("session-update/{a}"));
    assert_eq!(rt.state.id, a);
    assert_eq!(rt.state.page, Page::Firmware);
    assert!(rt.find("firmware-status").is_some());
    click(&mut rt, "nav/Layout");
    click(&mut rt, "firmware-badge");
    assert_eq!(rt.state.page, Page::Firmware);
    click(&mut rt, "nav/Layout");
    open_keyboards(&mut rt);
    click(&mut rt, &format!("session-update/{a}"));
    assert_eq!(rt.state.page, Page::Firmware);
    rt.state.edit_session(b);
    assert!(rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
}

#[test]
fn firmware_and_menu_offer_the_same_first_install_and_keep_the_current_edit() {
    for size in [(320., 640.), (820., 690.), (1360., 900.)] {
        let mut s = connected();
        let id = s.id;
        s.set_key(0, 17, 4);
        let mut rt = sized(s, size);
        for key in ["nav/Firmware", "keyboard-select"] {
            click(&mut rt, key);
            click(&mut rt, "install-firmware");
            assert!(rt.find("brand/zsa").is_some());
            assert_eq!(rt.state.sessions().count(), 1);
            change(&mut rt, |s| {
                s.route(id, |s| s.device_event(protocol::Event::Layer(1)))
            });
            assert!(rt.find("stock-back").is_some());
            click(&mut rt, "stock-back");
            assert_eq!(rt.state.id, id);
            assert_eq!(rt.state.page, Page::Layout);
            assert_eq!(rt.state.ui.layer, 1);
            assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
            assert!(rt.state.ready().unwrap().dirty);
            assert!(rt.state.manager.others.is_empty());
        }
    }
}

#[test]
fn virtual_and_firmware_setup_return_to_the_empty_editor() {
    let mut rt = runtime(State::new());
    for (key, back) in [
        ("add-virtual", "virtual-back"),
        ("nav/Firmware", "stock-back"),
    ] {
        click(&mut rt, key);
        click(&mut rt, back);
        assert!(rt.find("app-settings").is_some());
        assert!(rt.find("keyboard-empty").is_some());
        assert_eq!(rt.state.sessions().count(), 0);
    }
}

#[test]
fn switching_sessions_keeps_edits_and_routes_background_events() {
    let mut s = connected();
    let a = s.id;
    s.set_key(0, 17, 4);
    s.add_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
    let b = s.id;
    s.route(a, |s| s.device_event(protocol::Event::Layer(1)));
    assert_ne!(s.ready().unwrap().active_layer, Some(1));
    let mut rt = runtime(s);
    click(&mut rt, "keyboard-select");
    click(&mut rt, &format!("switch/{a}"));
    assert_eq!(rt.state.id, a);
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.active_layer, Some(1));
    assert_eq!(kb.key(0, 17), 4);
    assert!(kb.dirty);
    open_keyboards(&mut rt);
    assert!(rt.find("add-virtual").is_some());
    assert!(rt.find(&format!("keyboard-preview/{b}")).is_some());
    click(&mut rt, &format!("switch/{b}"));
    assert_eq!(rt.state.id, b);
    rt.state.remove_session(a);
    rt.state
        .route(a, |_| panic!("closed session received a reply"));
    assert_eq!(rt.state.sessions().count(), 1);
}

#[test]
fn virtual_picker_reaches_its_final_layout_on_the_first_frame() {
    let mut rt = runtime(connected());
    for (button, target) in [
        ("keyboard-select", "add-virtual"),
        ("add-virtual", "brand/zsa"),
        ("brand/zsa", "virtual/zsa/voyager-classic"),
        ("virtual-back", "brand/zsa"),
        ("virtual-back", "keyboard"),
    ] {
        let (x, y) = rt.find(button).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        let first = rt
            .presented(target)
            .unwrap_or_else(|| panic!("{target} missing after {button}"));
        settle(&mut rt);
        assert_eq!(first, rt.presented(target).unwrap(), "{button}");
    }
}

#[test]
fn a_long_keyboard_menu_scrolls_without_hiding_the_tools() {
    for size in [(412., 760.), (1024., 460.)] {
        let mut s = State::new();
        for board in keyboards::ALL.iter().cycle().take(12) {
            s.add_virtual(board);
        }
        let mut rt = sized(s, size);
        open_keyboards(&mut rt);
        let tools = rt.presented("add-virtual").unwrap().0;
        let [x, y, w, h] = rt.presented("keyboard-list").unwrap().0;
        let id = rt.state.sessions().last().unwrap().id;
        let key = format!("switch/{id}");
        assert!(
            rt.find(&key).unwrap().1 > y + h,
            "{size:?} last {:?} y={y} h={h}",
            rt.find(&key)
        );
        rt.wheel(x + w / 2., y + h / 2., -2600.);
        settle(&mut rt);
        assert_eq!(tools, rt.presented("add-virtual").unwrap().0);
        assert!((y..y + h).contains(&rt.find(&key).unwrap().1));
        click(&mut rt, &key);
        assert_eq!(rt.state.id, id);
    }
}

#[test]
fn empty_editor_offers_installation_and_a_virtual_defy() {
    for width in [320., 390., 740., 1360.] {
        let mut rt = sized(State::new(), (width, 700.));
        assert!(rt.find("quick-start").is_none());
        let elements = rt.elements();
        let has_heading = |title: &str| elements.iter().any(|e| e.text.as_deref() == Some(title));
        assert!(has_heading(tr!("devices.set_up_your_keyboard")));
        assert!(rt.find("overlay/placement").is_none());
        for key in [
            "try-demo",
            "overlay-settings",
            "app-settings",
            "add-virtual",
            "nav/Firmware",
            "github",
            "discord",
        ] {
            let [left, top, w, h] = rt.presented(key).unwrap().0;
            assert!(
                left >= 0. && left + w <= width && top + h <= 700.,
                "{width} {key}"
            );
        }
        click(&mut rt, "try-demo");
        assert!(rt.state.simulated());
        assert_eq!(
            rt.state.ready().unwrap().layout,
            Some(&keyboards::DYGMA_DEFY)
        );
        assert_eq!(rt.state.page, Page::Layout);
    }
}

#[test]
fn details_track_the_host_and_each_half_without_polling() {
    use crate::device::{Found, native::Worker};
    use protocol::{Event, Side};
    let mut state = connected();
    let id = state.id;
    let (worker, queue) = Worker::queued();
    state.port = Port::Native(worker);
    state.device = Some(Found {
        path: "test".into(),
        id: None,
        name: "Test keyboard".into(),
        bluetooth: true,
    });
    assert_eq!(state.connection_label(), "Bluetooth");
    let mut rt = runtime(state);
    open_details(&mut rt, id);
    assert!(rt.find(&format!("refresh-links/{id}")).is_none());
    let reading = |device, level, status| Side {
        connected: true,
        device,
        level: Some(level),
        status: Some(status),
        version: None,
    };
    for (sides, labels) in [
        (
            [1, 4].map(|device| Side {
                connected: true,
                device,
                status: Some(1),
                ..Side::default()
            }),
            [
                "Left half · Cable · No battery reading",
                "Right half · RF · No battery reading",
            ],
        ),
        (
            [reading(1, 47, 1), reading(4, 98, 0)],
            [
                "Left half · Cable · 47% · Charging",
                "Right half · RF · 98%",
            ],
        ),
        (
            [Side::default(), reading(10, 100, 2)],
            [
                "Left half · Disconnected · No battery reading",
                "Right half · Bluetooth · Full",
            ],
        ),
    ] {
        change(&mut rt, |s| {
            s.route(id, |s| s.device_event(Event::Telemetry(sides)))
        });
        for label in labels {
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.label.as_deref() == Some(label)),
                "{label}"
            );
        }
        assert!(queue.try_recv().is_err());
    }
    change(&mut rt, |s| {
        s.route(id, |s| s.device.as_mut().unwrap().bluetooth = false)
    });
    assert_eq!(
        rt.state.sessions().next().unwrap().connection_label(),
        "USB"
    );
}

#[test]
fn first_ready_keyboard_opens_and_the_next_takes_over_on_disconnect() {
    let mut s = State::new();
    let mut defy = connected();
    let mut corne = State::new();
    corne.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    let (a, b) = (defy.id, corne.id);
    defy.loading = true;
    corne.loading = true;
    s.manager.others.extend([defy, corne]);
    s.route(b, |s| s.loading = false);
    assert_eq!(s.id, b);
    s.set_key(0, 10, 4);
    s.route(a, |s| s.loading = false);
    assert_eq!(s.id, b);
    s.edit_session(a);
    s.route(a, |s| s.disconnected("Unplugged"));
    assert_eq!(s.id, b);
    assert_eq!(s.ready().unwrap().key(0, 10), 4);
    assert!(s.ready().unwrap().dirty);
}

#[test]
fn connecting_during_setup_or_settings_waits_until_the_user_returns() {
    for key in ["app-settings", "overlay-settings", "add-virtual"] {
        let mut rt = runtime(State::new());
        click(&mut rt, key);
        let keyboard = connected();
        let id = keyboard.id;
        change(&mut rt, |s| {
            s.manager.others.push(keyboard);
            s.route(id, |_| {});
        });
        assert_ne!(rt.state.id, id);
        click(
            &mut rt,
            if key == "add-virtual" {
                "virtual-back"
            } else {
                "settings-close"
            },
        );
        assert_eq!(rt.state.id, id);
        assert!(rt.find("keyboard").is_some());
    }
}

#[test]
fn settings_list_the_compiled_languages() {
    for size in [(320., 640.), (1360., 900.)] {
        let mut rt = sized(connected(), size);
        click(&mut rt, "app-logo");
        assert!(rt.state.ui.panel.is_none());
        if rt.find("app-settings").is_none() {
            open_keyboards(&mut rt);
        }
        click(&mut rt, "app-settings");
        click(&mut rt, "language");
        let ([x, y, w, h], _) = rt.presented("language-menu").unwrap();
        assert!(
            x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
            "{size:?} {x} {y} {w} {h}"
        );
        assert!(rt.find("language/auto").is_some());
        for locale in crate::i18n::LANGUAGE.locales() {
            assert!(rt.find(&format!("language/{}", locale.id())).is_some());
        }
        click(&mut rt, "language/en");
        assert_eq!(rt.state.manager.language, Some(0));
        assert!(rt.find("language-menu").is_none());
    }
}

#[test]
fn desktop_setup_and_settings_rely_on_automatic_detection() {
    for width in [320., 365., 390., 440., 500., 820., 1033.] {
        let mut rt = sized(State::new(), (width, 700.));
        let mut right = 0.;
        let y = rt.find("overlay-settings").unwrap().1;
        for key in ["overlay-settings", "app-settings", "discord", "github"] {
            let ([x, _, w, _], _) = rt.presented(key).unwrap();
            assert!(
                x >= right && x + w <= width - 20.,
                "{key} at {width}: {x} + {w}"
            );
            assert!((rt.find(key).unwrap().1 - y).abs() < 1.);
            if width <= 390. {
                assert_eq!(w, 36.);
            }
            right = x + w;
        }
        assert!(rt.find("connect-keyboard").is_none());
        click(&mut rt, "app-settings");
        assert!(rt.find("connect-keyboard").is_none());
    }
}

#[test]
fn unplugging_a_keyboard_with_its_firmware_panel_open_returns_to_the_other_layout() {
    let mut s = connected();
    let defy = s.id;
    s.add_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    s.device = Some(crate::device::Found {
        bluetooth: false,
        name: "Corne".into(),
        path: "corne".into(),
        id: None,
    });
    s.go(Page::Firmware);
    s.discovery_changed(vec![], true);
    assert_eq!(s.id, defy);
    assert_eq!(s.page, Page::Layout);
    assert_eq!(s.sessions().count(), 1);
}

#[test]
fn removing_a_background_keyboard_keeps_the_selected_layout() {
    let mut s = connected();
    let defy = s.id;
    s.add_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    let corne = s.id;
    let mut rt = runtime(s);
    open_details(&mut rt, defy);
    click(&mut rt, &format!("disconnect/{defy}"));
    assert_eq!(rt.state.id, corne);
    assert!(rt.find("dialog").is_none());
    assert_eq!(rt.state.sessions().count(), 1);
}

#[test]
fn installer_modal_fits_phones_tablets_and_desktops_and_retains_the_edit() {
    for size in [
        (320., 568.),
        (390., 844.),
        (844., 390.),
        (768., 1024.),
        (1024., 768.),
        (1360., 900.),
    ] {
        let mut s = connected();
        let id = s.id;
        s.ui.selected = Some(17);
        s.set_key(0, 17, 4);
        let mut rt = sized(s, size);
        let keyboard = rt.presented("keyboard").unwrap().0;
        open_keyboards(&mut rt);
        let [x, y, w, h] = rt.presented(&format!("switch/{id}")).unwrap().0;
        let [left, top, width, height] = rt.presented(&format!("details/{id}")).unwrap().0;
        assert!(left > x + w / 2. && left + width <= x + w && top >= y && top + height <= y + h);
        click(&mut rt, "install-firmware");
        assert_eq!(rt.presented("keyboard").unwrap().0, keyboard);
        let [x, y, w, h] = rt.presented("workspace-dialog").unwrap().0;
        assert!(x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1);
        for action in ["model-search", "stock-back"] {
            let [left, top, width, height] = rt.presented(action).unwrap().0;
            assert!(
                left >= x && top >= y && left + width <= x + w && top + height <= y + h,
                "{action} {size:?}"
            );
        }
        click_visible(&mut rt, "brand/zsa");
        assert!(rt.find("stock-zsa-voyager-classic").is_some());
        click(&mut rt, "stock-back");
        press(&mut rt, rune::Key::Escape, Default::default());
        assert!(rt.find("workspace-dialog").is_none());
        assert_eq!(rt.state.id, id);
        assert_eq!(rt.state.ui.selected, Some(17));
        assert!(rt.state.ready().unwrap().dirty);
    }
}

#[test]
fn the_installer_protects_active_flashes_and_recovery_from_accidental_dismissal() {
    use crate::app::{Flash, install::Stage};
    let mut s = connected();
    let id = s.id;
    s.show_installer();
    let target = firmware_installer::targets()
        .find(|t| t.keyboard == &keyboards::DYGMA_DEFY)
        .unwrap();
    s.select_install(target, false);
    s.flash = Flash::Entering;
    let mut rt = runtime(s);
    click(&mut rt, "stock-back");
    for flash in [Flash::Entering, Flash::Idle] {
        change(&mut rt, |s| {
            s.flash = flash;
            s.install.stage = Stage::Reconnect(None);
        });
        rt.pointer_down(5., 100.);
        rt.pointer_up(5., 100.);
        settle(&mut rt);
        press(&mut rt, rune::Key::Escape, Default::default());
        assert!(rt.find("workspace-dialog").is_some());
        assert!(rt.state.install.target.is_some());
    }
    click(&mut rt, "stock-back");
    assert!(rt.state.install.target.is_none());
    rt.pointer_down(5., 100.);
    rt.pointer_up(5., 100.);
    settle(&mut rt);
    assert!(rt.find("workspace-dialog").is_none());
    assert_eq!(rt.state.id, id);
}

#[test]
fn corne_installer_checks_side_and_writes_only_after_approval() {
    let root = std::env::temp_dir().join(format!("corne-ui-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("right.uf2");
    let mut raw = vec![0; 512];
    raw[..4].copy_from_slice(&0x20040000u32.to_le_bytes());
    raw[4..8].copy_from_slice(&0x26101u32.to_le_bytes());
    let image = firmware_installer::uf2::nice_nano(&raw, "foostan-corne-mini-36-right").unwrap();
    std::fs::write(&file, &image).unwrap();
    std::fs::write(
        root.join("INFO_UF2.TXT"),
        "UF2 Bootloader 0.9.2\nBoard-ID: nRF52840-nicenano\nSoftDevice: S140 6.1.1\n",
    )
    .unwrap();
    let app = rune::App::new(crate::app_spec());
    let mut s = State::new();
    s.handle = Some(app.handle());
    let mut rt = runtime(s);
    click(&mut rt, "nav/Firmware");
    click_visible(&mut rt, "brand/foostan");
    click_visible(&mut rt, "stock-foostan-corne-mini-36");
    assert!(rt.find("install-experimental").is_none());
    assert_eq!(
        rt.find("hosted-firmware").is_some(),
        cfg!(feature = "hosted-firmware")
    );
    click_visible(&mut rt, "nano-keep");
    for i in 0..2 {
        click_visible(&mut rt, &format!("nano-choose-{i}"));
        rt.resolve_file_dialog(Some(file.clone())).unwrap();
        settle(&mut rt);
        assert_eq!(rt.find("nano-install-1").is_some(), i == 1);
    }
    assert!(!rt.state.risk_cleared());
    click_visible(&mut rt, "accept-firmware-risk");
    click_visible(&mut rt, "nano-install-1");
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
    assert!(rt.state.flash.busy());
    rt.resolve_file_dialog(Some(root.clone())).unwrap();
    settle(&mut rt);
    let result = root.join("KEYBOARD.UF2");
    for _ in 0..100 {
        if std::fs::read(&result).ok().as_ref() == Some(&image) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(std::fs::read(result).unwrap(), image);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn corne_firmware_page_opens_the_same_installer() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
    let mut rt = runtime(s);
    click(&mut rt, "nav/Firmware");
    click_visible(&mut rt, "firmware-nano");
    assert!(rt.find("nano-choose-0").is_some());
    assert!(rt.find("nano-choose-1").is_some());
    click(&mut rt, "stock-back");
    assert!(rt.find("brand/foostan").is_some());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_setup_saves_the_embedded_rules_without_a_keyboard() {
    let mut rt = runtime(State::new());
    click(&mut rt, "linux-setup");
    assert!(rt.find("udev-copy").is_some());
    assert!(rt.find("udev-guide").is_some());
    click(&mut rt, "udev-download");
    let (kind, dialog) = rt.file_dialog().unwrap();
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(dialog.file_name.as_deref(), Some("70-keyhoarder.rules"));
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    click(&mut rt, "udev-download");
    let dir = std::env::temp_dir().join(format!("keyhoarder-udev-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("70-keyhoarder.rules");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    settle(&mut rt);
    let rules = std::fs::read_to_string(path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(
        rules,
        include_str!(concat!(env!("OUT_DIR"), "/70-keyhoarder.rules"))
    );
    assert!(rules.contains("Corne Mini 5"));
    click(&mut rt, "settings-close");
    assert!(rt.find("udev-download").is_none());
    click(&mut rt, "app-settings");
    click(&mut rt, "settings-linux-setup");
    assert!(rt.find("udev-download").is_some());
}

#[test]
fn catalogue_extension() {
    let Ok(id) = std::env::var("KEYHOARDER_TEST_KEYBOARD") else {
        return;
    };
    let (vendor, model) = id.split_once('/').unwrap();
    let board = keyboards::find(vendor, model).unwrap();
    let mut editor = runtime(State::new());
    click(&mut editor, "add-virtual");
    click(&mut editor, "model-search");
    editor.paste(vendor);
    settle(&mut editor);
    click(&mut editor, &format!("virtual/{id}"));
    assert_eq!(editor.state.ready().unwrap().layout, Some(board));
    let index = board.index(&board.keys[0]);
    let saved = editor.state.record().unwrap();
    let original = editor.state.ready().unwrap().keys[index];
    change(&mut editor, |s| {
        s.set_key(0, index, if original == 4 { 5 } else { 4 })
    });
    assert_ne!(editor.state.record().unwrap(), saved);
    change(&mut editor, |s| s.restore(&saved));
    settle(&mut editor);
    assert_eq!(editor.state.record().unwrap(), saved);
    assert!(!editor.state.supports_flash());
    assert_eq!(editor.state.ready().unwrap().components().len(), 2);
    let mut device = editor.state.ready().unwrap().device.clone();
    device.board = board.firmware[0].board.into();
    let (method, artifact) = firmware_installer::workflow::release(&device).unwrap();
    assert_eq!(method.artifacts().len(), 2);
    assert_eq!(artifact, board.firmware[0].artifact);
    device.board = "unknown".into();
    assert!(firmware_installer::workflow::release(&device).is_none());
    let mut installer = runtime(State::new());
    click(&mut installer, "nav/Firmware");
    click(&mut installer, "model-search");
    installer.paste(vendor);
    settle(&mut installer);
    let method = firmware_installer::workflow::methods(board).next().unwrap();
    assert_eq!(
        method.artifacts(),
        board
            .firmware
            .iter()
            .map(|f| f.artifact)
            .collect::<Vec<_>>()
    );
    click(&mut installer, &format!("stock-{}", method.id()));
    assert_eq!(
        installer.state.install.paired.as_ref().unwrap().board,
        board
    );
    let usb = (board.usb_vendor, board.usb_product);
    assert!(keyboards::find_usb(usb).is_none());
    assert!(keyboards::usb_candidates(usb).count() >= 2);
}
