use super::*;
use config_protocol::Event;

#[test]
fn background_defaults_to_none_and_reads_saved_colours() {
    assert_eq!(Options::default().background, Background::None);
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
        assert_eq!(options.background, background);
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
fn on_key_follows_resolved_actions_across_layers_and_ignores_raw_keys() {
    for board in keyboards::ALL {
        let mut s = State::new();
        s.connect_virtual(board);
        s.change_overlay(|o| o.mode = Mode::Shortcut);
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
        assert!(s.overlay_source().is_none());
        s.device_event(hold);
        s.device_event(Event::Layer(1));
        let stamp = s.overlay_source().unwrap().0;
        assert_eq!(stamp.held, keys);
        assert_eq!(stamp.layer, 1);
        s.device_event(release);
        assert!(s.overlay_source().is_none());
        s.device_event(tap);
        s.device_event(hold);
        s.device_event(release);
        assert!(s.overlay_source().is_some());
        s.device_event(tap);
        assert!(s.overlay_source().is_none());
        s.change_overlay(|o| o.mode = Mode::Off);
        s.device_event(tap);
        assert!(s.overlay_source().is_none());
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
fn focused_overlay_is_opt_in_except_for_explicit_previews() {
    let mut s = State::new();
    s.connect_demo();
    s.change_overlay(|o| o.mode = Mode::Always);
    s.manager.desktop.focused = true;
    assert!(s.overlay_source().is_none());
    s.change_overlay(|o| o.show_focused = true);
    assert!(s.overlay_source().is_some());
    s.change_overlay(|o| o.show_focused = false);
    s.manager.desktop.preview_until = Some(3.);
    assert!(s.overlay_source().is_some());
    s.change_overlay(|o| o.mode = Mode::Off);
    assert!(s.overlay_source().is_none());
}

#[test]
fn saved_overlay_dimensions_override_the_defaults() {
    let mut options = Options::from_saved(r#"{"width":1400,"opacity":80}"#).unwrap();
    options.validate();
    assert_eq!((options.width_percent, options.opacity), (31, 80));
    options.width_percent = u16::MAX;
    options.validate();
    assert_eq!(options.width_percent, 100);
}

#[test]
fn saved_options_validate_size_and_ignore_old_key_selections() {
    let mut options: Options =
        serde_json::from_str(r#"{"mode":"Shortcut","shortcut":17}"#).unwrap();
    assert_eq!(
        options,
        Options {
            mode: Mode::Shortcut,
            ..Options::default()
        }
    );
    options.width_percent = 1;
    options.opacity = 300;
    options.fade_in_ms = 6000;
    options.fade_out_ms = 6000;
    options.show_delay_ms = 6000;
    options.validate();
    assert_eq!(options.width_percent, Options::WIDTH.0);
    assert_eq!(options.opacity, Options::OPACITY.1);
    assert_eq!(options.fade_in_ms, 1000);
    assert_eq!((options.show_delay_ms, options.fade_out_ms), (5000, 1000));
    let saved = serde_json::to_string(&options).unwrap();
    assert_eq!(serde_json::from_str::<Options>(&saved).unwrap(), options);
    assert!(!saved.contains("shortcut"));
}

#[test]
fn shared_options_keep_overlay_keys_independent() {
    let mut s = State::new();
    s.connect_demo();
    s.change_overlay(|o| o.mode = Mode::Shortcut);
    let first = s.id;
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let second = s.id;
    s.go_home();
    let tap = Event::Overlay {
        toggle: true,
        held: false,
    };
    s.route(first, |s| s.device_event(tap));
    s.route(second, |s| s.device_event(tap));
    assert_eq!(s.overlay_source().unwrap().0.id, second);
    s.route(second, |s| s.device_event(tap));
    assert_eq!(s.overlay_source().unwrap().0.id, first);
    s.change_overlay(|o| o.mode = Mode::Off);
    s.change_overlay(|o| o.mode = Mode::Shortcut);
    assert!(s.overlay_source().is_none());
}

#[test]
fn holding_another_overlay_key_temporarily_takes_over_a_pinned_layout() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::DYGMA_DEFY);
    s.change_overlay(|o| o.mode = Mode::Shortcut);
    let defy = s.id;
    s.add_virtual(&keyboards::ZSA_MOONLANDER);
    let moonlander = s.id;
    s.go_home();
    s.route(defy, |s| {
        s.device_event(Event::Overlay {
            toggle: true,
            held: false,
        });
        s.simulate_key(17);
    });
    let hold = |held| Event::Overlay {
        toggle: false,
        held,
    };
    s.route(moonlander, |s| s.device_event(hold(true)));
    s.route(defy, |s| s.simulate_key(17));
    let (stamp, kb) = s.overlay_source().unwrap();
    assert_eq!(stamp.id, moonlander);
    assert_eq!(kb.layout, Some(&keyboards::ZSA_MOONLANDER));
    s.route(moonlander, |s| s.device_event(Event::Layer(1)));
    assert_eq!(s.overlay_source().unwrap().0.layer, 1);
    s.route(moonlander, |s| s.device_event(hold(false)));
    let (stamp, kb) = s.overlay_source().unwrap();
    assert_eq!((stamp.id, stamp.layer), (defy, 0));
    assert_eq!(kb.layout, Some(&keyboards::DYGMA_DEFY));
}

#[test]
fn tray_tracks_the_shared_mode_and_active_keyboard() {
    let mut s = State::new();
    assert_eq!(s.overlay_status(), "Disabled");
    s.change_overlay(|o| o.mode = Mode::Shortcut);
    assert_eq!(s.overlay_status(), "Waiting for a keyboard");
    s.connect_demo();
    assert_eq!(s.overlay_status(), "Waiting for the Overlay key");
    for mode in Mode::ALL {
        s.change_overlay(|o| o.mode = mode);
        let menu = tray_menu(s.manager.desktop.options.mode, s.overlay_status());
        let TrayItem::Submenu { items, .. } = &menu[1] else {
            panic!("Missing Overlay menu")
        };
        let checked: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TrayItem::Check {
                    id, checked: true, ..
                } => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(checked, [mode.id()]);
    }
    s.change_overlay(|o| o.mode = Mode::Always);
    s.manager.desktop.shown = Some(s.overlay_source().unwrap().0);
    assert_eq!(s.overlay_status(), keyboards::DYGMA_DEFY.display_name);
    s.change_overlay(|o| o.mode = Mode::Off);
    assert_eq!(s.overlay_status(), "Disabled");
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
    let options = Options {
        mode: Mode::Always,
        width_percent: 40,
        opacity: 85,
        show_delay_ms: 2000,
        fade_in_ms: 100,
        ..Options::default()
    };
    let mut state = State::new();
    state.connect_virtual(&keyboards::DYGMA_DEFY);
    let mut window = Window::new(App::new(crate::app_spec()).handle());
    window.frame = Some(Frame::new(
        state.ready().unwrap(),
        0,
        options,
        state.manager.appearance,
    ));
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
    window.prepare_reveal(options.fade_in_ms, &mut tx);
    let ready = request + Duration::from_millis(140);
    window.advance(ready, &mut tx);
    let initial = window.alpha.get();
    assert!(initial > 0. && (255. * initial).round() == 0.);
    assert!(tx.wakes.is_empty());

    let env = rune::Env {
        system_dark: true,
        scale: 1.,
    };
    let mut rt = rune::Runtime::new(window, crate::ui::overlay::view, (1920., 1080.), env);
    rt.frame(0.);
    let commits = rt.present_view_commits();
    rt.state.begin_reveal(ready, &mut tx);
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
    assert!(rt.state.fade.is_none());
    assert!(tx.wakes.is_empty());
}

#[test]
fn late_surface_callbacks_cannot_restart_cancelled_or_reversed_fades() {
    let mut window = Window::new(App::new(crate::app_spec()).handle());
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
    assert_eq!(previous.fade_in_ms, 100);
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
    assert!(!Options::default().primary_display);
    let saved = Options::from_saved(r#"{"primary_display":true,"width":2700}"#).unwrap();
    assert!(saved.primary_display);
    assert_eq!(saved.width_percent, 60);
    assert_eq!(
        Options::from_saved(&serde_json::to_string(&saved).unwrap()).unwrap(),
        saved
    );
}
