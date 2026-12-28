use super::*;
use config_protocol::Event;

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
        s.select_layer(1);
        s.show_layer(0);
        assert_eq!(s.overlay_source().unwrap().0.layer, 1);
        assert_eq!(original, s.record().unwrap());
        assert!(!s.ready().unwrap().dirty);
        s.set_default_layer(1);
        assert!(s.overlay_source().is_none());
        s.select_layer(0);
        assert_eq!(s.overlay_source().unwrap().0.layer, 0);
        assert!(s.overlay.file.is_none());
    }
}

#[test]
fn on_key_follows_resolved_actions_across_layers_and_ignores_raw_keys() {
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
    s.change_overlay(|o| o.mode = Mode::Always);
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
fn only_an_explicit_preview_covers_the_configurator() {
    let mut s = State::new();
    s.connect_demo();
    s.change_overlay(|o| o.mode = Mode::Always);
    s.manager.desktop.focused = true;
    assert!(s.overlay_source().is_none());
    s.manager.desktop.preview_until = Some(3.);
    assert!(s.overlay_source().is_some());
    s.change_overlay(|o| o.mode = Mode::Off);
    assert!(s.overlay_source().is_none());
}

#[test]
fn saved_options_validate_size_and_ignore_old_key_selections() {
    let mut options: Options =
        serde_json::from_str(r#"{"mode":"Shortcut","shortcut":17}"#).unwrap();
    assert_eq!(options, Options::default());
    let json = serde_json::to_string(&options).unwrap();
    assert_eq!(serde_json::from_str::<Options>(&json).unwrap(), options);
    options.width = 1;
    options.opacity = 300;
    options.validate();
    assert_eq!(options.width, Options::WIDTH.0);
    assert_eq!(options.opacity, Options::OPACITY.1);
    assert!(!json.contains("shortcut"));
}
