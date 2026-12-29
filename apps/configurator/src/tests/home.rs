use super::*;

#[test]
fn home_logo_stays_put_when_editing_one_keyboard() {
    use crate::ui::theme::Theme;
    for theme in [Theme::Dark, Theme::Light] {
        for width in [
            320., 390., 520., 680., 720., 768., 820., 1024., 1120., 1204., 1280., 1360., 1910.,
        ] {
            let mut s = connected();
            s.manager.appearance = theme;
            let edit = format!("edit-device/{}", s.id);
            s.go_home();
            let mut rt = sized(s, (width, 720.));
            let before = rt.presented("home-logo").unwrap().0;
            for (button, logo) in [(edit.as_str(), "nav/Home"), ("nav/Home", "home-logo")] {
                let (x, y) = rt.find(button).unwrap();
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1. / 60.);
                assert_eq!(rt.presented(logo).unwrap().0, before, "{theme:?} {width}");
                settle(&mut rt);
                assert_eq!(rt.presented(logo).unwrap().0, before, "{theme:?} {width}");
            }
        }
    }
}

#[test]
fn keyboard_details_leave_home_actions_aligned() {
    let mut s = connected();
    let defy = s.id;
    s.add_virtual(&keyboards::ZSA_MOONLANDER);
    let moonlander = s.id;
    s.go_home();
    let mut rt = sized(s, (1024., 700.));
    let card = format!("session/{defy}");
    let before = rt.presented(&card).unwrap().0;
    for action in ["disconnect", "details", "edit-device"] {
        let y = |id| rt.find(&format!("{action}/{id}")).unwrap().1;
        assert!((y(defy) - y(moonlander)).abs() < 1., "{action}");
    }
    click(&mut rt, &format!("details/{defy}"));
    assert!(rt.find("dialog").is_some());
    assert!(rt.find(&format!("reload/{defy}")).is_some());
    assert!(rt.find(&format!("reload/{moonlander}")).is_none());
    assert_eq!(rt.presented(&card).unwrap().0, before);
    press(&mut rt, rune::Key::Escape, Default::default());
    assert!(rt.find("dialog").is_none());
}

#[test]
fn disconnecting_returns_to_empty_home() {
    let mut rt = runtime(connected());
    let id = rt.state.id;
    open_home(&mut rt);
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
fn home_and_the_virtual_chooser_fill_the_available_width() {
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
fn wide_home_fits_more_keyboards_in_a_row_and_scales_the_previews() {
    for count in 1..=keyboards::ALL.len().min(4) {
        let mut state = State::new();
        for board in &keyboards::ALL[..count] {
            state.add_virtual(board);
        }
        state.go_home();
        let rt = sized(state, (1910., 720.));
        let [x, _, width, _] = rt.presented("device-grid").unwrap().0;
        assert!((x + width / 2. - 955.).abs() < 1.);
        let mut edge = x;
        let mut top = None;
        for session in rt.state.sessions() {
            let [left, y, w, _] = rt.presented(&format!("session/{}", session.id)).unwrap().0;
            assert!(
                (left - edge).abs() < 1.,
                "{count}: {left} {edge} {w} {width}"
            );
            assert_eq!(*top.get_or_insert(y), y);
            edge = left + w + 16.;
            let [_, _, board, _] = rt
                .presented(&format!("home-keyboard/{}", session.id))
                .unwrap()
                .0;
            assert!((w - board - 44.).abs() < 1., "{count}: {w} {board}");
            if count <= 2 {
                let [_, _, _, h] = rt
                    .presented(&format!("home-preview/{}", session.id))
                    .unwrap()
                    .0;
                assert!(h > 250.);
                let [_, y, _, h] = rt
                    .presented(&format!("edit-device/{}", session.id))
                    .unwrap()
                    .0;
                assert!(y + h <= 720.);
            }
        }
        assert!((edge - 16. - x - width).abs() < 1.);
        assert!((rt.find("language").unwrap().1 - rt.find("app-settings").unwrap().1).abs() < 1.);
    }
}

#[test]
fn a_single_card_fits_the_keyboard_on_wide_and_short_screens() {
    for board in keyboards::ALL {
        let mut s = State::new();
        s.add_virtual(board);
        let id = s.id;
        s.go_home();
        let rt = sized(s, (1983., 650.));
        let bounds = |name: &str| rt.presented(&format!("{name}/{id}")).unwrap().0;
        let [x, y, width, height] = bounds("session");
        let [px, py, pw, ph] = bounds("home-preview");
        let [kx, ky, kw, kh] = bounds("home-keyboard");
        assert!((x + width / 2. - 991.5).abs() < 1.);
        assert!(y + height <= 650.);
        assert!((kx - px - 10.).abs() < 1. && (ky - py - 10.).abs() < 1.);
        assert!((pw - kw - 20.).abs() < 1. && (ph - kh - 20.).abs() < 1.);
        assert!((kw / kh - board.width / board.height).abs() < 0.01);
    }
}

#[test]
fn taller_home_uses_two_rows_when_the_previews_can_be_larger() {
    let mut state = State::new();
    for _ in 0..4 {
        state.add_virtual(&keyboards::DYGMA_DEFY);
    }
    state.go_home();
    let rt = sized(state, (1910., 1080.));
    let cards: Vec<_> = rt
        .state
        .sessions()
        .map(|s| rt.presented(&format!("session/{}", s.id)).unwrap().0)
        .collect();
    let [left, top, width, height] = cards[0];
    assert_eq!(cards[1][1], top);
    assert!(cards[1][0] >= left + width);
    assert_eq!(cards[2][0], left);
    assert!(cards[2][1] >= top + height);
    let [_, y, _, h] = rt.presented("page-body").unwrap().0;
    let spare = y + h - cards[3][1] - cards[3][3];
    assert!((0.0..36.).contains(&spare), "{spare}");
}

#[test]
fn model_search_matches_brand_and_model_and_resets() {
    let mut rt = runtime(State::new());
    click(&mut rt, "add-virtual");
    click(&mut rt, "model-search");
    rt.paste("zSa");
    settle(&mut rt);
    assert!(rt.find("virtual/zsa/voyager").is_some());
    assert!(rt.find("virtual/zsa/moonlander").is_some());
    assert!(rt.find("virtual/dygma/defy").is_none());
    rt.paste(" moon");
    settle(&mut rt);
    assert!(rt.find("virtual/zsa/voyager").is_none());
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
    click(&mut rt, "virtual/foostan/corne-mini");
    assert_eq!(
        rt.state.ready().unwrap().layout,
        Some(&keyboards::FOOSTAN_CORNE_MINI)
    );
}

#[test]
fn firmware_search_includes_only_installable_models_and_keeps_the_filter_on_back() {
    let mut rt = runtime(State::new());
    click(&mut rt, "nav/Firmware");
    assert!(rt.find("brand/foostan").is_none());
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
        found("ZSA Voyager", "/dev/hidraw11"),
    ];
    change(&mut rt, |s| {
        s.page = Page::Devices;
        s.scanned(both);
        s.connect_single();
    });
    assert!(!rt.state.port.is_open());
    assert!(rt.find("connect-found/0").is_some() && rt.find("connect-found/1").is_some());
    change(&mut rt, |s| s.scanned(Vec::new()));
    assert!(matches!(rt.state.link, Link::Idle));
    assert!(rt.find("keyboard-empty").is_some());
    assert!(rt.find("connect-found/0").is_none());
}

#[test]
fn light_keyboard_selector_and_home_highlight_actions_on_hover() {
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
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let active = format!("switch/{}", s.id);
    let mut rt = runtime(s);
    hovered(&mut rt, "keyboard-select");
    click(&mut rt, "keyboard-select");
    let selected = fill(&rt, &active);
    assert_ne!(hovered(&mut rt, &other), selected);
    hovered(&mut rt, &active);
    let id = rt.state.id;
    assert!(rt.find("keyboard-home").is_none());
    click(&mut rt, "keyboard-select");
    click(&mut rt, "nav/Home");
    let p = rt.state.manager.appearance.palette(true);
    assert_eq!(
        hovered(&mut rt, &format!("disconnect/{id}")),
        Some(p.bad.alpha(0.09))
    );
    for key in ["add-virtual", &format!("details/{id}")] {
        assert_eq!(fill(&rt, key), Some(p.card));
        hovered(&mut rt, key);
    }
    click(&mut rt, &format!("details/{id}"));
    let reload = format!("reload/{id}");
    assert_eq!(fill(&rt, &reload), Some(p.card));
    hovered(&mut rt, &reload);
    click(&mut rt, "close-details");
    let edit = &format!("edit-device/{id}");
    assert_eq!(fill(&rt, edit), Some(p.primary));
    hovered(&mut rt, edit);
    click(&mut rt, edit);
    assert_eq!(rt.state.page, Page::Layout);
}

#[test]
fn update_badges_open_the_right_keyboard_and_preserve_other_edits() {
    let mut s = connected();
    let a = s.id;
    s.kb.as_mut().unwrap().firmware_status =
        crate::app::FirmwareStatus::compare("0.1.9", "0.1.10".parse().unwrap());
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let b = s.id;
    s.set_key(0, 17, 4);
    let mut rt = runtime(s);
    assert!(rt.find("firmware-badge").is_none());
    open_home(&mut rt);
    assert!(rt.find(&format!("session-update/{b}")).is_none());
    click(&mut rt, &format!("session-update/{a}"));
    assert_eq!(rt.state.id, a);
    assert_eq!(rt.state.page, Page::Firmware);
    assert!(rt.find("firmware-status").is_some());
    click(&mut rt, "nav/Layout");
    click(&mut rt, "firmware-badge");
    assert_eq!(rt.state.page, Page::Firmware);
    click(&mut rt, "nav/Layout");
    open_home(&mut rt);
    click(&mut rt, &format!("session-update/{a}"));
    assert_eq!(rt.state.page, Page::Firmware);
    rt.state.edit_session(b);
    assert!(rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
}

#[test]
fn logo_returns_home_without_losing_sessions_or_edits() {
    for size in [(390., 720.), (820., 690.), (1360., 900.)] {
        let mut s = connected();
        let id = s.id;
        s.set_key(0, 17, 4);
        let mut rt = sized(s, size);
        open_home(&mut rt);
        assert!(rt.find("workspace-dialog").is_none());
        assert!(rt.find("keyboard").is_none());
        click_visible(&mut rt, &format!("edit-device/{id}"));
        click(&mut rt, "nav/Home");
        assert!(rt.find("workspace-dialog").is_none());
        assert!(rt.find("keyboard").is_none());
        assert!(rt.find("app-settings").is_some());
        assert!(rt.find("nav/Firmware").is_some());
        assert_eq!(rt.state.sessions().count(), 1);
        change(&mut rt, |s| {
            s.route(id, |s| s.device_event(protocol::Event::Layer(1)))
        });
        click_visible(&mut rt, &format!("edit-device/{id}"));
        assert_eq!(rt.state.id, id);
        assert_eq!(rt.state.ui.layer, 1);
        assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
        assert!(rt.state.ready().unwrap().dirty);
        assert!(rt.state.manager.others.is_empty());

        change(&mut rt, |s| s.add_virtual(&keyboards::ZSA_VOYAGER));
        let second = rt.state.id;
        click(&mut rt, "nav/Home");
        assert_eq!(rt.state.sessions().count(), 2);
        for session in [id, second] {
            assert!(rt.find(&format!("edit-device/{session}")).is_some());
        }
        click_visible(&mut rt, &format!("edit-device/{second}"));
        assert_eq!(rt.state.id, second);
        open_home(&mut rt);
        assert!(rt.find("workspace-dialog").is_none());
        assert!(rt.find(&format!("edit-device/{id}")).is_some());
    }
}

#[test]
fn home_leaves_virtual_selection_and_firmware_setup() {
    let mut rt = runtime(State::new());
    for key in ["add-virtual", "nav/Firmware"] {
        click(&mut rt, key);
        click(&mut rt, "nav/Home");
        assert!(rt.find("app-settings").is_some());
        assert!(rt.find("nav/Home").is_none());
        assert_eq!(rt.state.sessions().count(), 0);
    }
}

#[test]
fn switching_sessions_keeps_edits_and_routes_background_events() {
    let mut s = connected();
    let a = s.id;
    s.set_key(0, 17, 4);
    s.add_virtual(&keyboards::ZSA_VOYAGER);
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
    open_home(&mut rt);
    assert!(rt.find("add-virtual").is_some());
    assert!(rt.find(&format!("home-preview/{b}")).is_some());
    click(&mut rt, &format!("edit-device/{b}"));
    assert_eq!(rt.state.id, b);
    rt.state.remove_session(a);
    rt.state
        .route(a, |_| panic!("closed session received a reply"));
    assert_eq!(rt.state.sessions().count(), 1);
}

#[test]
fn virtual_picker_reaches_its_final_layout_on_the_first_frame() {
    let mut rt = runtime(connected());
    let edit = format!("edit-device/{}", rt.state.id);
    for (button, target) in [
        ("nav/Home", "add-virtual"),
        ("add-virtual", "brand/zsa"),
        ("brand/zsa", "virtual/zsa/voyager"),
        ("virtual-back", "brand/zsa"),
        ("virtual-back", "add-virtual"),
        (&edit, "keyboard"),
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
fn overflowing_home_keeps_the_scrollbar_outside_cards() {
    for size in [(412., 760.), (1024., 620.)] {
        let mut s = connected();
        s.add_virtual(&keyboards::ZSA_VOYAGER);
        s.add_virtual(&keyboards::ZSA_MOONLANDER);
        s.go(Page::Devices);
        let mut rt = sized(s, size);
        let [x, y, w, h] = rt.presented("page-body").unwrap().0;
        for session in rt.state.sessions() {
            let key = format!("session/{}", session.id);
            let [left, _, width, _] = rt.presented(&key).unwrap().0;
            assert!(
                left + width <= x + w + 1.,
                "{size:?}: {left} + {width} > {x} + {w}"
            );
        }
        rt.wheel(x + w / 2., y + h / 2., -2600.);
        settle(&mut rt);
        let id = rt.state.sessions().last().unwrap().id;
        let [_, bottom, _, height] = rt.presented(&format!("edit-device/{id}")).unwrap().0;
        assert!(bottom >= y && bottom + height <= y + h + 1., "{size:?}");
        let [_, top, _, height] = rt.presented("home").unwrap().0;
        assert!(top + height <= y + h + 1., "{size:?}");
    }
}

#[test]
fn empty_home_offers_a_virtual_defy() {
    for width in [320., 390., 740., 1360.] {
        let mut rt = sized(State::new(), (width, 700.));
        assert!(rt.find("quick-start").is_none());
        let elements = rt.elements();
        let has_heading = |title: &str| elements.iter().any(|e| e.text.as_deref() == Some(title));
        assert!(has_heading(tr!("devices.set_up_your_keyboard")));
        assert!(rt.find("overlay/placement").is_none());
        for key in [
            "try-defy",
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
        click(&mut rt, "try-defy");
        assert!(rt.state.simulated());
        assert_eq!(
            rt.state.ready().unwrap().layout,
            Some(&keyboards::DYGMA_DEFY)
        );
        assert_eq!(rt.state.page, Page::Layout);
    }
}

#[test]
fn home_tracks_the_host_and_each_half_without_polling() {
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
    state.go_home();
    let mut rt = runtime(state);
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
fn auto_open_requires_one_keyboard_on_home() {
    let mut s = State::new();
    assert!(!s.should_open_editor());
    let keyboard = crate::device::Found {
        bluetooth: false,
        name: "Test".into(),
        path: "test".into(),
        id: None,
    };
    s.scanned(vec![keyboard.clone()]);
    assert!(s.should_open_editor());
    for panel in crate::app::DesktopPanel::ALL {
        s.open_panel(panel);
        assert!(!s.should_open_editor());
        s.close_panel();
        assert!(s.should_open_editor());
    }
    s.go_home();
    s.toggle_open_editor();
    assert!(!s.should_open_editor());
    s.toggle_open_editor();
    assert!(s.should_open_editor());
    s.manager.found.push(keyboard);
    assert!(!s.should_open_editor());
}

#[test]
fn home_lists_the_compiled_languages() {
    for size in [(320., 640.), (1360., 900.)] {
        let mut rt = sized(State::new(), size);
        click(&mut rt, "language");
        let ([x, y, w, h], _) = rt.presented("language-menu").unwrap();
        assert!(x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1);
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
fn desktop_home_and_settings_rely_on_automatic_detection() {
    for width in [320., 365., 390., 440., 500., 820., 1033.] {
        let mut rt = sized(State::new(), (width, 700.));
        let mut right = 0.;
        let y = rt.find("nav/Firmware").unwrap().1;
        for key in [
            "nav/Firmware",
            "add-virtual",
            "overlay-settings",
            "app-settings",
            "discord",
            "github",
        ] {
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
