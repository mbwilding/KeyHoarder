use super::*;
use config_protocol::Event;

#[test]
fn background_defaults_to_none_and_reads_saved_colours() {
    assert_eq!(Options::default().layer.background, Background::None);
    for (json, background) in [
        ("{}", Background::None),
        (r#"{"background":null}"#, Background::None),
        (r#"{"background":"Theme"}"#, Background::Theme),
        (
            r#"{"background":[12,90,180]}"#,
            Background::Custom([12, 90, 180]),
        ),
    ] {
        let options = Options::from_saved(json).unwrap();
        assert_eq!(options.layer.background, background);
        let saved = serde_json::to_string(&options).unwrap();
        assert_eq!(Options::from_saved(&saved), Some(options));
    }
}

#[test]
fn every_model_follows_the_device_and_respects_its_default_layer() {
    for layout in keyboards::ALL {
        let mut s = State::new();
        s.connect_virtual(layout);
        assert!(s.overlay_source().is_none());
        let original = s.record().unwrap();
        s.change_overlay(|o| o.mode = Mode::Always);
        let (stamp, kb) = s.overlay_source().unwrap();
        assert_eq!(kb.layout, Some(layout));
        assert_eq!(stamp.layer, 0);
        s.change_overlay(|o| o.mode = Mode::Layers);
        assert!(s.overlay_source().is_none());
        let target = 9;
        s.select_layer(target);
        s.show_layer(0);
        assert_eq!(s.overlay_source().unwrap().0.layer, target);
        assert_eq!(original, s.record().unwrap());
        assert!(!s.ready().unwrap().dirty);
        s.set_default_layer(target);
        assert!(s.overlay_source().is_none());
        s.select_layer(0);
        assert_eq!(s.overlay_source().unwrap().0.layer, 0);
    }
}

#[test]
fn overlay_action_toggles_once_per_tap_or_hold_on_every_model() {
    for board in keyboards::ALL {
        let mut s = State::new();
        s.connect_virtual(board);
        let tap = Event::Overlay {
            toggle: true,
            held: false,
        };
        let hold = Event::Overlay {
            toggle: false,
            held: true,
        };
        let release = Event::Overlay {
            toggle: false,
            held: false,
        };
        let mut keys = [0; KEY_BYTES];
        keys[0] = 1;
        s.device_event(Event::Keys(keys));
        s.sync_overlay();
        assert!(s.overlay_source().is_none());
        for event in [hold, hold, Event::Layer(1), release] {
            s.device_event(event);
            s.sync_overlay();
            assert!(s.overlay_source().is_some());
        }
        let stamp = s.overlay_source().unwrap().0;
        assert_eq!(stamp.held, keys);
        assert_eq!(stamp.layer, 1);
        s.device_event(tap);
        s.sync_overlay();
        assert!(s.overlay_source().is_none());
        s.device_event(tap);
        s.sync_overlay();
        assert!(s.overlay_source().is_some());
    }
}

#[test]
fn background_sessions_follow_activity_and_remove_stale_images() {
    let mut s = State::new();
    s.connect_demo();
    let defy = s.id;
    s.change_overlay(|o| o.mode = Mode::Always);
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let voyager = s.id;
    s.go_home();
    assert_eq!(s.overlay_source().unwrap().0.id, voyager);
    s.route(defy, |s| s.simulate_key(17));
    assert_eq!(s.overlay_source().unwrap().0.id, defy);
    s.route(voyager, |s| s.device_event(Event::Layer(1)));
    assert_eq!(s.overlay_source().unwrap().0.id, voyager);
    s.remove_session(voyager);
    assert_eq!(s.overlay_source().unwrap().0.id, defy);
    s.remove_session(defy);
    assert!(s.overlay_source().is_none());
}

#[test]
fn saved_overlay_dimensions_override_the_defaults() {
    let mut options = Options::from_saved(r#"{"width":1400,"opacity":80}"#).unwrap();
    options.validate();
    assert_eq!(
        (options.layer.width_percent, options.layer.opacity),
        (31, 80)
    );
    options.layer.width_percent = u16::MAX;
    options.validate();
    assert_eq!(options.layer.width_percent, 100);
}

#[test]
fn saved_options_validate_size_and_ignore_old_key_selections() {
    let mut options: Options = Options::from_saved(r#"{"mode":"Shortcut","shortcut":17}"#).unwrap();
    assert_eq!(
        options,
        Options {
            mode: Mode::Always,
            ..Options::default()
        }
    );
    options.layer.width_percent = 1;
    options.layer.opacity = 300;
    options.layer.fade_in_ms = 6000;
    options.layer.fade_out_ms = 6000;
    options.layer.show_delay_ms = 6000;
    options.validate();
    assert_eq!(options.layer.width_percent, Appearance::WIDTH.0);
    assert_eq!(options.layer.opacity, Appearance::OPACITY.1);
    assert_eq!(options.layer.fade_in_ms, 1000);
    assert_eq!(
        (options.layer.show_delay_ms, options.layer.fade_out_ms),
        (5000, 1000)
    );
    let saved = serde_json::to_string(&options).unwrap();
    assert_eq!(serde_json::from_str::<Options>(&saved).unwrap(), options);
    assert!(!saved.contains("shortcut"));
}

#[test]
fn keystroke_limits_migrate_and_slider_values_survive_restart() {
    for (json, limit) in [
        (r#"{"keys":{"history":false,"limit":3}}"#, 1),
        (r#"{"keys":{"history":true,"limit":4}}"#, 4),
        (r#"{"keys":{"limit":0}}"#, 1),
        (r#"{"keys":{"limit":99}}"#, 10),
    ] {
        let mut options = Options::from_saved(json).unwrap();
        assert_eq!(options.keys.limit, limit);
        options.speed.window = 7;
        options.speed.history = 73;
        let saved = serde_json::to_string(&options).unwrap();
        assert_eq!(Options::from_saved(&saved), Some(options));
    }
}

#[test]
fn a_background_keyboard_toggles_every_view_without_losing_preferences_or_replaying_input() {
    let mut s = State::new();
    s.connect_demo();
    let first = s.id;
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    s.change_overlay(|o| {
        o.mode = Mode::Layers;
        o.speed.mode = SpeedMode::Typing;
        o.keys.mode = KeyMode::All;
        o.speed.appearance.x = 700;
        o.keys.limit = 3;
    });
    let before = s.manager.desktop.options;
    s.device_event(Event::Keys([0; KEY_BYTES]));
    let key = s
        .ready()
        .unwrap()
        .keys
        .iter()
        .position(|code| *code == 4)
        .unwrap();
    s.simulate_key(key);
    assert!(s.overlay.input.last_key().is_some());
    let action = Event::Overlay {
        toggle: true,
        held: false,
    };
    s.route(first, |k| k.device_event(action));
    assert!(!s.manager.desktop.options.enabled);
    assert!(s.overlay.input.last_key().is_none());
    assert!(s.overlay.input.last_typing().is_none());
    s.device_event(action);
    s.sync_overlay();
    assert_eq!(s.manager.desktop.options, before);
    let saved = serde_json::to_string(&before).unwrap();
    assert_eq!(Options::from_saved(&saved), Some(before));
    assert!(s.overlay.input.keys(Instant::now(), before.keys).is_none());
}

#[test]
fn tray_tracks_the_master_switch_and_offers_a_separate_privacy_control() {
    let mut s = State::new();
    assert_eq!(s.overlay_status(), "Disabled");
    s.change_overlay(|o| o.mode = Mode::Layers);
    assert_eq!(s.overlay_status(), "Waiting for a keyboard");
    s.connect_demo();
    assert_eq!(s.overlay_status(), "Waiting for a layer change");
    for keys in [KeyMode::Shortcuts, KeyMode::All, KeyMode::Off] {
        s.change_overlay(|o| o.keys.mode = keys);
        for _ in 0..2 {
            let options = s.manager.desktop.options;
            let menu = tray_menu(options, s.overlay_status());
            let TrayItem::Submenu { items, .. } = &menu[1] else {
                panic!("Missing Overlay menu")
            };
            assert!(items.iter().any(|i|matches!(i,TrayItem::Check{id,checked,..} if id=="overlay-master" && *checked==options.enabled)));
            assert_eq!(items.len(), if keys == KeyMode::Off { 3 } else { 4 });
            s.toggle_overlay();
        }
    }
}

#[test]
fn saved_positions_and_monitors_migrate_and_disconnected_displays_fall_back() {
    let options = Options::from_saved(
        r#"{"mode":"Layers","align":"Right","top":true,"primary_display":true}"#,
    )
    .unwrap();
    assert!(options.enabled);
    assert_eq!((options.layer.x, options.layer.y), (10000, 0));
    let mut d = Desktop {
        options,
        ..Default::default()
    };
    let monitor = |name: &str, width, primary| rune::Display {
        name: Some(name.into()),
        size: (width, 1080),
        position: (0, 0),
        primary,
        id: None,
        scale: 1.,
    };
    d.replace_displays(vec![
        monitor("DP-1", 1920, true),
        monitor("DP-2", 2560, false),
    ]);
    d.options.keys.appearance.display = d.monitor_choice(1);
    assert!(!d.same_display(View::Layer, View::Keys));
    d.replace_displays(vec![
        monitor("DP-2", 2560, false),
        monitor("DP-1", 1920, true),
    ]);
    assert_eq!(d.screen(View::Keys).0, 2560.);
    d.replace_displays(vec![monitor("DP-1", 1920, true)]);
    assert!(d.same_display(View::Layer, View::Keys));
    assert_eq!(d.screen(View::Keys).0, 1920.);
    d.replace_displays(vec![
        monitor("DP-1", 1920, true),
        monitor("DP-2", 2560, false),
    ]);
    assert_eq!(d.screen(View::Keys).0, 2560.);
}

#[test]
fn show_delay_requires_a_continuous_trigger_from_one_keyboard() {
    let mut delay = ShowDelay::default();
    let now = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(delay.waiting(Some(1), 0, now), None);
    assert_eq!(delay.waiting(Some(1), 500, now), Some(ms(500)));
    assert_eq!(delay.waiting(Some(1), 500, now + ms(499)), Some(ms(1)));
    assert_eq!(delay.waiting(None, 500, now + ms(499)), None);
    assert!(delay.0.is_none());
    assert_eq!(delay.waiting(Some(1), 500, now + ms(600)), Some(ms(500)));
    assert_eq!(delay.waiting(Some(2), 500, now + ms(700)), Some(ms(500)));
    assert_eq!(delay.waiting(Some(2), 500, now + ms(1200)), None);
}

#[test]
fn delayed_reveal_gets_the_full_fade_without_rebuilding_the_keyboard() {
    let options = Appearance {
        width_percent: 40,
        opacity: 85,
        show_delay_ms: 2000,
        fade_in_ms: 100,
        ..Appearance::default()
    };
    let mut state = State::new();
    state.connect_virtual(&keyboards::DYGMA_DEFY);
    let mut window = Window::new(App::new(crate::app_spec()).handle());
    window.panes[0].frame = Some(Frame {
        content: Content::layer(state.ready().unwrap(), 0),
        appearance: options,
        layouts: Default::default(),
        theme: state.manager.appearance,
    });
    let mut tx = rune::Tx::default();
    let mut delay = ShowDelay::default();
    let trigger = Instant::now();
    let wait = delay
        .waiting(Some(state.id), options.show_delay_ms, trigger)
        .unwrap();
    let request = trigger + wait;
    assert_eq!(
        delay.waiting(Some(state.id), options.show_delay_ms, request),
        None
    );
    window.panes[0].prepare_reveal(options.fade_in_ms, &mut tx);
    let ready = request + Duration::from_millis(140);
    window.advance(ready, &mut tx);
    let initial = window.panes[0].alpha.get();
    assert!(initial > 0. && (255. * initial).round() == 0.);
    assert!(tx.wakes.is_empty());

    let env = rune::Env {
        system_dark: true,
        scale: 1.,
    };
    let mut rt = rune::Runtime::new(window, crate::ui::overlay::view, (1920., 1080.), env);
    rt.frame(0.);
    let commits = rt.present_view_commits();
    rt.state.panes[0].begin_reveal(ready, &mut tx);
    for ms in (5..=100).step_by(5) {
        assert_eq!(tx.wakes.pop(), Some(Duration::ZERO));
        rt.state.advance(ready + Duration::from_millis(ms), &mut tx);
        rt.frame(0.005);
        let overlay = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("overlay"))
            .unwrap();
        let expected = 0.85 * (initial + (1. - initial) * ms as f32 / 100.);
        assert!((overlay.opacity * overlay.layer_opacity - expected).abs() < 0.001);
        assert_eq!(rt.present_view_commits(), commits);
    }
    assert!(rt.state.panes[0].fade.is_none());
    assert!(tx.wakes.is_empty());
}

#[test]
fn late_surface_callbacks_cannot_restart_cancelled_or_reversed_fades() {
    let mut window = Pane::new();
    let mut tx = rune::Tx::default();
    let now = Instant::now();
    window.prepare_reveal(100, &mut tx);
    window.reset_fade();
    window.begin_reveal(now, &mut tx);
    assert!(window.fade.is_none() && tx.wakes.is_empty());

    window.prepare_reveal(100, &mut tx);
    let initial = window.alpha.get();
    window.animate(Some(now), 0., 100, &mut tx);
    window.begin_reveal(now + Duration::from_millis(25), &mut tx);
    window.advance(now + Duration::from_millis(50), &mut tx);
    assert_eq!(window.alpha.get(), initial / 2.);
    window.prepare_reveal(0, &mut tx);
    assert_eq!(window.alpha.get(), 1.);
    assert!(window.fade.is_none());
}

#[test]
fn fades_can_reverse_from_partial_opacity_or_finish_instantly() {
    let mut fade = Fade {
        start: Some(Instant::now()),
        from: 0.,
        to: 1.,
        duration: Duration::from_millis(500),
    };
    assert_eq!(fade.sample(Duration::ZERO).0, 0.);
    assert_eq!(fade.sample(fade.duration), (1., Duration::ZERO));
    fade.from = fade.sample(Duration::from_millis(250)).0;
    fade.to = 0.;
    assert_eq!(fade.sample(Duration::ZERO).0, 0.5);
    assert_eq!(fade.sample(Duration::from_millis(250)).0, 0.25);
    assert_eq!(fade.sample(fade.duration), (0., Duration::ZERO));
    fade.duration = Duration::ZERO;
    assert_eq!(fade.sample(Duration::ZERO), (0., Duration::ZERO));
    fade.to = 1.;
    assert_eq!(fade.sample(Duration::ZERO), (1., Duration::ZERO));
}

#[test]
fn other_layers_uses_live_bindings_and_follows_discard() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::DYGMA_DEFY);
    s.change_overlay(|o| o.mode = Mode::Layers);
    s.device_event(Event::Layer(9));
    assert!(s.overlay_source().is_some());
    for code in [keycode::LAYER_LOCK, keycode::LAYER_TOGGLE] {
        s.set_key(0, 17, code + 9);
        assert!(s.ready().unwrap().dirty);
        assert!(s.overlay_source().is_none());
        s.change_overlay(|o| o.include_persistent = true);
        assert_eq!(s.overlay_source().unwrap().0.layer, 9);
        s.change_overlay(|o| o.include_persistent = false);
        assert!(s.overlay_source().is_none());
    }
    s.set_key(0, 17, keycode::ONESHOT_LAYER + 1);
    assert!(s.overlay_source().is_some());
    s.set_key(0, 17, keycode::LAYER_LOCK + 9);
    assert!(s.overlay_source().is_none());
    s.discard();
    assert!(s.overlay_source().is_some());
}

#[test]
fn including_persistent_layers_survives_restart_and_skips_the_default() {
    let previous = Options::from_saved(r#"{"mode":"Layers","fade_in_ms":100}"#).unwrap();
    assert!(!previous.include_persistent);
    assert_eq!(previous.layer.fade_in_ms, 100);
    let options = Options {
        include_persistent: true,
        ..previous
    };
    let saved = serde_json::to_string(&options).unwrap();
    let mut s = State::new();
    s.connect_demo();
    s.manager.desktop.options = Options::from_saved(&saved).unwrap();
    assert_eq!(s.manager.desktop.options, options);
    s.set_key(0, 17, keycode::LAYER_TOGGLE + 9);
    s.device_event(Event::Layer(9));
    assert_eq!(s.overlay_source().unwrap().0.layer, 9);
    s.set_default_layer(9);
    assert!(s.overlay_source().is_none());
    s.device_event(Event::Layer(0));
    assert_eq!(s.overlay_source().unwrap().0.layer, 0);
}

#[test]
fn a_held_shift_can_show_a_layer_that_also_has_a_permanent_binding() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::DYGMA_DEFY);
    s.set_key(0, 17, keycode::LAYER_LOCK + 6);
    s.set_key(0, 18, keycode::tap_hold_layer(6, 4));
    s.change_overlay(|o| o.mode = Mode::Layers);
    s.simulate_key(18);
    assert_eq!(s.overlay_source().unwrap().0.layer, 6);
    s.simulate_key(18);
    assert!(s.overlay_source().is_none());
    s.simulate_key(17);
    s.simulate_key(17);
    assert_eq!(s.ready().unwrap().active_layer, Some(6));
    assert!(s.overlay_source().is_none());
    s.simulate_key(18);
    assert!(s.overlay_source().is_none());
    s.change_overlay(|o| o.mode = Mode::Always);
    assert!(s.overlay_source().is_some());
}

#[test]
fn moonlander_toggle_and_shift_target_the_same_layer() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_MOONLANDER);
    s.change_overlay(|o| o.mode = Mode::Layers);
    let kb = s.ready().unwrap();
    let position = |code| {
        kb.keys[..kb.positions()]
            .iter()
            .position(|&c| c == code)
            .unwrap()
    };
    let shift = position(keycode::LAYER_SHIFT + 1);
    let toggle = position(keycode::LAYER_TOGGLE + 1);
    s.simulate_key(shift);
    assert_eq!(s.overlay_source().unwrap().0.layer, 1);
    s.simulate_key(shift);
    assert!(s.overlay_source().is_none());
    s.simulate_key(toggle);
    s.simulate_key(toggle);
    assert_eq!(s.ready().unwrap().active_layer, Some(1));
    assert!(s.overlay_source().is_none());
}

#[test]
fn short_fades_have_no_minimum_duration() {
    for (from, to) in [(0., 1.), (1., 0.)] {
        for ms in [0, 1, 5, 10] {
            let duration = Duration::from_millis(ms);
            let fade = Fade {
                start: Some(Instant::now()),
                from,
                to,
                duration,
            };
            assert_eq!(fade.sample(Duration::ZERO).1, duration);
            assert_eq!(fade.sample(duration), (to, Duration::ZERO));
            assert_eq!(fade.sample(Duration::from_millis(16)), (to, Duration::ZERO));
        }
    }
}

#[test]
fn follow_cursor_is_default_and_primary_is_remembered() {
    assert_eq!(Options::default().layer.display, DisplayChoice::Cursor);
    let saved = Options::from_saved(r#"{"primary_display":true,"width":2700}"#).unwrap();
    assert_eq!(saved.layer.display, DisplayChoice::Primary);
    assert_eq!(saved.layer.width_percent, 60);
    assert_eq!(
        Options::from_saved(&serde_json::to_string(&saved).unwrap()).unwrap(),
        saved
    );
}
