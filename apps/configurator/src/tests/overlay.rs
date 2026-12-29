use super::*;
use crate::app::overlay::{Background, Calculation, DisplayChoice, KeyMode, Mode, SpeedMode, View};

fn settings() -> Runtime<State> {
    let mut rt = sized(State::new(), (1000., 2000.));
    click(&mut rt, "overlay-settings");
    rt
}

fn slide(rt: &mut Runtime<State>, label: &str, end: f32) {
    let [x, y, w, h] = rt.presented(&format!("overlay/{label}")).unwrap().0;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w * end, y + h / 2.);
    settle(rt);
}

#[test]
fn desktop_modals_preserve_the_edit_and_return_to_the_same_screen() {
    for (width, height) in [
        (320., 640.),
        (390., 760.),
        (820., 700.),
        (1024., 600.),
        (1360., 900.),
    ] {
        let mut s = connected();
        s.set_key(0, 17, 4);
        s.ui.selected = Some(17);
        let saved = s.record().unwrap();
        let id = s.id;
        let mut rt = sized(s, (width, height));
        for screen in [Page::Layout, Page::Devices] {
            if screen == Page::Devices {
                click(&mut rt, "nav/Home");
            }
            for (key, control, other) in [
                ("overlay-settings", "overlay/view/Layer", "appearance"),
                ("app-settings", "appearance", "overlay/view/Layer"),
            ] {
                if screen == Page::Layout && rt.find(key).is_none() {
                    click(&mut rt, "keyboard-select");
                }
                click(&mut rt, key);
                assert_eq!(rt.state.page, screen);
                assert!(rt.find(control).is_some(), "{width} {screen:?} {key}");
                assert!(rt.find(other).is_none());
                let [x, y, w, h] = rt.presented("workspace-dialog").unwrap().0;
                assert!(
                    x >= 0. && y >= 0. && x + w <= width && y + h <= height,
                    "{width} {screen:?} {key} {x} {y} {w} {h}"
                );
                if key == "overlay-settings" {
                    assert!(rt.find("overlay/master").is_none());
                    click(&mut rt, "overlay/view/Speed");
                    assert_eq!(rt.state.manager.desktop.selected, View::Speed);
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Escape,
                        mods: Default::default(),
                    });
                    settle(&mut rt);
                } else {
                    click(&mut rt, "settings-close");
                }
                assert!(rt.state.ui.desktop_panel.is_none());
                assert!(rt.find("workspace-dialog").is_none());
                assert_eq!(rt.state.page, screen);
                let session = rt.state.sessions().find(|s| s.id == id).unwrap();
                assert_eq!(session.record().unwrap(), saved);
                assert_eq!(session.ui.selected, Some(17));
                assert!(session.ready().unwrap().dirty);
            }
        }
    }
}

#[test]
fn overlay_scrolls_independently_of_the_editor_and_window_controls() {
    let mut rt = sized(connected(), (1024., 600.));
    let board = rt.presented("keyboard").unwrap().0;
    click(&mut rt, "overlay-settings");
    let close = rt.find("settings-close").unwrap();
    let tray = rt.find("window-tray").unwrap();
    let [x, y, w, h] = rt.presented("overlay/settings/Layer").unwrap().0;
    let canvas = rt.presented("overlay/canvas").unwrap().0;
    let (_, control) = rt.find("overlay/Fade out").unwrap();
    assert!(control > y + h);
    rt.wheel(x + w / 2., y + h / 2., y + h / 2. - control);
    settle(&mut rt);
    assert!((y..y + h).contains(&rt.find("overlay/Fade out").unwrap().1));
    assert_eq!(rt.presented("overlay/canvas").unwrap().0, canvas);
    click(&mut rt, "overlay/view/Speed");
    assert!((y..y + h).contains(&rt.find("overlay/speed/Typing").unwrap().1));
    assert_eq!(rt.find("settings-close").unwrap(), close);
    assert_eq!(rt.find("window-tray").unwrap(), tray);
    click(&mut rt, "settings-close");
    assert_eq!(rt.presented("keyboard").unwrap().0, board);
}

#[test]
fn opening_overlay_stops_recording_without_closing_the_macro_editor() {
    let mut s = connected();
    s.new_macro();
    s.toggle_recording();
    assert!(s.ui.macro_recording);
    let index = s.ui.macro_index;
    let mut rt = runtime(s);
    click(&mut rt, "overlay-settings");
    assert!(!rt.state.ui.macro_recording);
    assert!(rt.find("overlay/preview").is_some());
    let (_, y) = rt.find("workspace-scrim").unwrap();
    rt.pointer_down(4., y);
    rt.pointer_up(4., y);
    settle(&mut rt);
    assert!(rt.state.ui.desktop_panel.is_none());
    assert!(rt.state.ui.macro_open);
    assert_eq!(rt.state.ui.macro_index, index);
}

#[test]
fn configure_overlay_on_every_virtual_keyboard_without_writing_settings() {
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        let id = state.id;
        state.go_home();
        let mut rt = sized(state, (1360., 2000.));
        click(&mut rt, "overlay-settings");
        click_visible(&mut rt, "overlay/Always");
        assert_eq!(rt.state.manager.desktop.options.mode, Mode::Always);
        assert!(rt.find("overlay/include-persistent").is_none());
        click_visible(&mut rt, "overlay/canvas");
        assert_eq!(rt.state.manager.desktop.options.layer.y, 5000);
        click_visible(&mut rt, "overlay/reset");
        assert_eq!(rt.state.manager.desktop.options.layer.y, 10000);
        click_visible(&mut rt, "overlay/Layers");
        assert!(!rt.state.manager.desktop.options.include_persistent);
        click_visible(&mut rt, "overlay/include-persistent");
        assert!(rt.state.manager.desktop.options.include_persistent);
        click_visible(&mut rt, &format!("overlay/layer/{id}/1"));
        let kb = rt.state.sessions().next().unwrap().ready().unwrap();
        assert_eq!(kb.active_layer, Some(1));
        assert!(!kb.dirty);
        click_visible(&mut rt, "overlay/Off");
        assert_eq!(rt.state.manager.desktop.options.mode, Mode::Off);
        assert!(rt.find("overlay/include-persistent").is_none());
    }
}

#[test]
fn the_overlay_key_and_resume_button_restore_the_last_configuration() {
    let mut state = connected();
    state.go_home();
    let mut rt = sized(state, (1080., 2000.));
    click(&mut rt, "overlay-settings");
    click(&mut rt, "overlay/Layers");
    click(&mut rt, "overlay/view/Speed");
    click(&mut rt, "overlay/speed/Typing");
    click(&mut rt, "overlay/view/Keys");
    click(&mut rt, "overlay/keys/Shortcuts");
    let configured = rt.state.manager.desktop.options;
    assert!(configured.enabled && View::ALL.into_iter().all(|v| configured.active(v)));

    let overlay_key = |s: &mut State| {
        s.device_event(protocol::Event::Overlay {
            toggle: true,
            held: false,
        });
        s.sync_overlay();
    };
    change(&mut rt, overlay_key);
    assert!(!rt.state.manager.desktop.options.enabled);
    click(&mut rt, "overlay/resume");
    assert_eq!(rt.state.manager.desktop.options, configured);
    assert!(rt.find("overlay/resume").is_none());
    change(&mut rt, overlay_key);
    assert!(!rt.state.manager.desktop.options.enabled);
    change(&mut rt, overlay_key);
    assert_eq!(rt.state.manager.desktop.options, configured);
}

#[test]
fn restoring_defaults_only_resets_the_selected_view() {
    let mut rt = settings();
    let defaults = rt.state.manager.desktop.options;
    click(&mut rt, "overlay/Layers");
    click(&mut rt, "overlay/include-persistent");
    click(&mut rt, "overlay/custom");
    click(&mut rt, "overlay/view/Speed");
    click(&mut rt, "overlay/speed/Typing");
    slide(&mut rt, "history", 0.65);
    click(&mut rt, "overlay/view/Keys");
    click(&mut rt, "overlay/keys/All");
    slide(&mut rt, "limit", 1.);
    click(&mut rt, "overlay/Primary");
    let before = rt.state.manager.desktop.options;
    click(&mut rt, "overlay/defaults");
    let after = rt.state.manager.desktop.options;
    assert_eq!(after.keys, defaults.keys);
    assert_eq!(after.speed, before.speed);
    assert!(after.enabled && after.include_persistent);
    click(&mut rt, "overlay/view/Speed");
    click(&mut rt, "overlay/defaults");
    assert_eq!(rt.state.manager.desktop.options.speed, defaults.speed);
    assert_eq!(rt.state.manager.desktop.options.layer, before.layer);
    click(&mut rt, "overlay/view/Layer");
    click(&mut rt, "overlay/defaults");
    assert_eq!(rt.state.manager.desktop.options, defaults);
}

#[test]
fn speed_windows_and_triggers_do_not_change_other_views() {
    let mut rt = settings();
    let before = rt.state.manager.desktop.options;
    click(&mut rt, "overlay/place/Speed");
    assert_eq!(rt.state.manager.desktop.selected, View::Speed);
    click(&mut rt, "overlay/speed/Typing");
    slide(&mut rt, "window", 0.57);
    slide(&mut rt, "history", 0.5);
    let options = rt.state.manager.desktop.options;
    assert_eq!((options.speed.window, options.speed.history), (7, 75));
    slide(&mut rt, "window", 1.);
    slide(&mut rt, "history", 1.);
    click(&mut rt, "overlay/calculation/Continuous");
    assert_eq!(
        rt.state.manager.desktop.options.speed.calculation,
        Calculation::Continuous
    );
    click(&mut rt, "overlay/calculation/Active");
    slide(&mut rt, "threshold", 1.);
    slide(&mut rt, "idle", 1.);
    slide(&mut rt, "Opacity", 0.);
    click(&mut rt, "overlay/Primary");
    let options = rt.state.manager.desktop.options;
    let speed = options.speed;
    assert_eq!(speed.mode, SpeedMode::Typing);
    assert_eq!(speed.calculation, Calculation::Active);
    assert_eq!((speed.window, speed.history), (10, 120));
    assert_eq!((speed.threshold, speed.idle), (10, 30));
    assert_eq!(speed.appearance.opacity, 10);
    assert_eq!(speed.appearance.display, DisplayChoice::Primary);
    assert_eq!(options.layer, before.layer);
    assert_eq!(options.keys, before.keys);
    click(&mut rt, "overlay/speed/Always");
    assert_eq!(
        rt.state.manager.desktop.options.speed.mode,
        SpeedMode::Always
    );
    click(&mut rt, "overlay/speed/Off");
    assert!(!rt.state.manager.desktop.options.enabled);
}

#[test]
fn the_canvas_follows_the_selected_monitor_and_falls_back_when_unplugged() {
    let mut rt = settings();
    let primary = rune::Display {
        id: None,
        name: Some("Laptop".into()),
        position: (0, 0),
        size: (1920, 1080),
        scale: 1.,
        primary: true,
    };
    let portrait = rune::Display {
        id: None,
        name: Some("Portrait".into()),
        position: (1920, 0),
        size: (2160, 3840),
        scale: 2.,
        primary: false,
    };
    change(&mut rt, |s| {
        s.overlay_displays(vec![primary.clone(), portrait])
    });
    click(&mut rt, "overlay/view/Speed");
    click(&mut rt, "overlay/monitor/1");
    let [_, _, w, h] = rt.presented("overlay/canvas").unwrap().0;
    assert!(w < h && h > 550. && rt.find("overlay/place/Speed").is_some());
    assert!((w / h - 9. / 16.).abs() < 0.001);
    let (x, y) = rt.find("overlay/place/Speed").unwrap();
    let (cx, cy) = rt.find("overlay/canvas").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    let a = rt.state.manager.desktop.editing_appearance(View::Speed);
    assert_eq!((a.x, a.y, a.width_percent), (5000, 5000, 18));
    assert!(rt.find("overlay/place/Layer").is_some());
    assert!(rt.find("overlay/edit-screen/0").is_none());
    let saved = rt.state.manager.desktop.options.speed.appearance.display;
    change(&mut rt, |s| s.overlay_displays(vec![primary]));
    let [_, _, w, h] = rt.presented("overlay/canvas").unwrap().0;
    assert!(w > h && rt.find("overlay/place/Layer").is_some());
    assert_eq!(
        rt.state.manager.desktop.options.speed.appearance.display,
        saved
    );
}

#[test]
fn keystroke_history_is_optional_and_all_keys_displays_a_privacy_warning() {
    let mut rt = settings();
    let warning = |rt: &Runtime<State>| {
        let elements = rt.elements();
        let notice = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("overlay/privacy"))
            .unwrap();
        assert_eq!(notice.text.as_deref(), Some(tr!("overlay.privacy")));
        notice.text_color
    };
    click(&mut rt, "overlay/Always");
    click(&mut rt, "overlay/view/Keys");
    assert_eq!(rt.state.manager.desktop.options.keys.mode, KeyMode::Off);
    click(&mut rt, "overlay/keys/Shortcuts");
    let muted = warning(&rt);
    assert_eq!(rt.state.manager.desktop.options.keys.limit, 1);
    slide(&mut rt, "limit", 1.);
    slide(&mut rt, "timeout", 1.);
    click(&mut rt, "overlay/keys/All");
    let keys = rt.state.manager.desktop.options.keys;
    assert_eq!(keys.mode, KeyMode::All);
    assert_ne!(warning(&rt), muted);
    assert_eq!((keys.limit, keys.timeout_ms), (10, 10000));
    slide(&mut rt, "limit", 0.);
    assert_eq!(rt.state.manager.desktop.options.keys.limit, 1);
    click(&mut rt, "overlay/keys/Off");
    assert_eq!(warning(&rt), muted);
    let options = rt.state.manager.desktop.options;
    assert!(options.enabled && options.mode == Mode::Always);
}

#[test]
fn software_rendering_keeps_the_defy_thumb_keys_selectable() {
    let mut rt = runtime(connected());
    rt.set_render_tier(Some(rune::RenderTier::SoftwareCpu));
    settle(&mut rt);
    let board = &keyboards::DYGMA_DEFY;
    for key in board.keys.iter().filter(|key| key.r != 0.) {
        let index = board.index(key);
        click(&mut rt, &format!("key/{index}"));
        assert_eq!(rt.state.ui.selected, Some(index));
    }
}

#[test]
fn dragging_a_corner_can_resize_the_overlay_to_full_width() {
    let mut rt = settings();
    click(&mut rt, "overlay/Always");
    let initial = rt.state.manager.desktop.options.layer;
    assert_eq!((initial.width_percent, initial.opacity), (40, 85));
    assert!(rt.find("overlay/Width").is_none());
    let (x, y) = rt.find("overlay/resize/Layer/1").unwrap();
    let [_, _, w, h] = rt.presented("overlay/canvas").unwrap().0;
    rt.pointer_down(x, y);
    rt.pointer_move(x + w, y - h);
    rt.pointer_up(x + w, y - h);
    settle(&mut rt);
    let options = rt.state.manager.desktop.options.layer;
    assert_eq!((options.width_percent, options.opacity), (100, 85));
}

#[test]
fn overlay_timing_sliders_and_display_preferences_are_independent() {
    let mut rt = settings();
    assert_eq!(rt.state.manager.desktop.options.mode, Mode::Off);
    click_visible(&mut rt, "overlay/Always");
    let timings = |s: &State| {
        let o = s.manager.desktop.options.layer;
        (o.show_delay_ms, o.fade_in_ms, o.fade_out_ms)
    };
    assert_eq!(timings(&rt.state), (0, 0, 0));
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|el| el.text.as_deref() == Some(tr!("overlay.instant")))
            .count(),
        3
    );
    for (label, expected) in [
        ("Delay", (1365, 0, 0)),
        ("Fade in", (1365, 273, 0)),
        ("Fade out", (1365, 273, 273)),
    ] {
        let ([x, y, w, h], _) = rt.presented(&format!("overlay/{label}")).unwrap();
        let point = (x + w * 0.273, y + h / 2.);
        rt.pointer_down(point.0, point.1);
        rt.pointer_up(point.0, point.1);
        settle(&mut rt);
        assert_eq!(timings(&rt.state), expected);
    }
    for (end, expected) in [(1., (5000, 1000, 1000)), (0., (0, 0, 0))] {
        for label in ["Delay", "Fade in", "Fade out"] {
            slide(&mut rt, label, end);
        }
        assert_eq!(timings(&rt.state), expected);
    }
    click_visible(&mut rt, "overlay/Primary");
    assert_eq!(
        rt.state.manager.desktop.options.layer.display,
        DisplayChoice::Primary
    );
    click_visible(&mut rt, "overlay/Follow Cursor");
    assert_eq!(
        rt.state.manager.desktop.options.layer.display,
        DisplayChoice::Cursor
    );
}

#[test]
fn overlay_background_choices_switch_the_panel_and_picker() {
    let mut rt = settings();
    click_visible(&mut rt, "overlay/Always");
    assert_eq!(
        rt.state.manager.desktop.options.layer.background,
        Background::None
    );
    assert!(rt.find("overlay/background-picker").is_none());
    click_visible(&mut rt, "overlay/custom");
    let colour = rt.state.manager.desktop.options.layer.background;
    assert!(matches!(colour, Background::Custom(_)));
    assert!(rt.find("overlay/background-picker").is_some());
    click_visible(&mut rt, "overlay/theme");
    assert_eq!(
        rt.state.manager.desktop.options.layer.background,
        Background::Theme
    );
    assert!(rt.find("overlay/background-picker").is_none());
    click_visible(&mut rt, "overlay/none");
    assert_eq!(
        rt.state.manager.desktop.options.layer.background,
        Background::None
    );
    click_visible(&mut rt, "overlay/custom");
    assert_eq!(rt.state.manager.desktop.options.layer.background, colour);
}

#[test]
fn shift_slows_overlay_drag_without_jumping_when_modifiers_change() {
    let mut state = State::new();
    state.manager.desktop.options.layer.fade_in_ms = 100;
    let mut rt = sized(state, (1000., 2000.));
    click(&mut rt, "overlay-settings");
    click(&mut rt, "overlay/Always");
    let [x, y, w, h] = rt.presented("overlay/Fade in").unwrap().0;
    let y = y + h / 2.;
    let fade = |rt: &Runtime<State>| rt.state.manager.desktop.options.layer.fade_in_ms;
    shift(&mut rt, true);
    rt.pointer_down(x + 0.25 * w, y);
    settle(&mut rt);
    assert_eq!(fade(&rt), 100);
    rt.pointer_move(x + 0.45 * w, y);
    settle(&mut rt);
    assert_eq!(fade(&rt), 104);
    shift(&mut rt, false);
    rt.pointer_move(x + 0.55 * w, y);
    settle(&mut rt);
    assert_eq!(fade(&rt), 204);
    shift(&mut rt, true);
    rt.pointer_move(x + 0.6 * w, y);
    settle(&mut rt);
    shift(&mut rt, false);
    rt.pointer_up(x + 0.6 * w, y);
    settle(&mut rt);
    assert_eq!(fade(&rt), 205);
    press(&mut rt, rune::Key::Right, Default::default());
    assert_eq!(fade(&rt), 206);
}

#[test]
fn overlay_help_is_visible_and_does_not_change_settings() {
    for width in [390., 1080.] {
        let mut rt = sized(State::new(), (width, 2400.));
        click(&mut rt, "overlay-settings");
        click(&mut rt, "overlay/Always");
        let initial = rt.state.manager.desktop.options;
        let elements = rt.elements();
        let [x, _, w, _] = rt.presented("overlay/canvas").unwrap().0;
        assert!(x >= 0. && x + w <= width);
        assert!(
            elements
                .iter()
                .any(|el| el.help.as_deref() == Some(tr!("overlay.position_help")))
        );
        let mut left = None;
        for help in [
            tr!("overlay.always_help"),
            tr!("overlay.display_help"),
            tr!("overlay.opacity_help"),
            tr!("overlay.delay_help"),
            tr!("overlay.fade_in_help"),
            tr!("overlay.fade_out_help"),
            tr!("overlay.background_help"),
        ] {
            let icon = elements
                .iter()
                .find(|el| el.help.as_deref() == Some(help))
                .unwrap();
            let [x, y, w, h] = icon.rect;
            assert!(
                icon.focusable && x >= 0. && x + w <= width && w > 0.,
                "{width} {help} {:?}",
                icon.rect
            );
            assert_eq!(x, *left.get_or_insert(x), "{width} {help}");
            if help == tr!("overlay.delay_help") {
                let label = elements
                    .iter()
                    .find(|el| el.text.as_deref() == Some(tr!("overlay.delay")))
                    .unwrap();
                assert!(x + w <= label.rect[0]);
                rt.pointer_down(x + w / 2., y + h / 2.);
                rt.pointer_up(x + w / 2., y + h / 2.);
                settle(&mut rt);
                assert_eq!(rt.state.notice.as_ref().map(|n| n.1.as_str()), Some(help));
                assert_eq!(rt.state.manager.desktop.options, initial);
            }
        }
    }
}

#[test]
fn large_overlay_dialog_fits_the_taller_column() {
    let mut rt = sized(connected(), (1920., 1654.));
    click(&mut rt, "overlay-settings");
    for view in View::ALL {
        click(&mut rt, &format!("overlay/view/{view:?}"));
        let [_, y, w, h] = rt.presented("workspace-dialog").unwrap().0;
        let bottom = |id: &str| {
            let [_, y, _, h] = rt.presented(id).unwrap().0;
            y + h
        };
        let last_card = if view == View::Layer {
            bottom(&format!("overlay/virtual/{}", rt.state.id))
        } else {
            bottom("overlay/timing")
        };
        let content = bottom("overlay/placement").max(last_card);
        assert!(w > 1400. && h < 1100., "{view:?} {w} × {h}");
        assert!(
            (0.0..=32.0).contains(&(y + h - content)),
            "{view:?} {y} {h} {content}"
        );
    }
}

#[test]
fn narrow_overlay_dialog_keeps_a_scrollable_settings_column() {
    let mut rt = sized(State::new(), (390., 760.));
    click(&mut rt, "overlay-settings");
    click(&mut rt, "overlay/view/Speed");
    let [x, y, w, h] = rt.presented("overlay/settings/stacked").unwrap().0;
    assert!(h > 400.);
    rt.wheel(x + w / 2., y + h / 2., -2200.);
    settle(&mut rt);
    assert!((y..y + h).contains(&rt.find("overlay/Fade out").unwrap().1));
}

fn monitors() -> [rune::Display; 2] {
    [("DP-1", (1920, 1080)), ("DP-2", (1080, 1920))].map(|(name, size)| rune::Display {
        id: Some(rune::DisplayId::from_raw(if name == "DP-1" {
            1
        } else {
            2
        })),
        name: Some(name.into()),
        position: (if name == "DP-1" { 0 } else { 1920 }, 0),
        primary: name == "DP-1",
        size,
        scale: 1.,
    })
}

#[test]
fn layout_selection_keeps_follow_cursor_and_survives_monitor_changes() {
    let mut rt = sized(State::new(), (1520., 1024.));
    click(&mut rt, "overlay-settings");
    let [main, mut portrait] = monitors();
    change(&mut rt, |s| s.overlay_displays(vec![main.clone()]));
    assert!(rt.find("overlay/edit-screen/0").is_none());
    click(&mut rt, "overlay/canvas");
    let position = |rt: &Runtime<State>| rt.state.manager.desktop.editing_appearance(View::Layer);
    let first = position(&rt);
    assert_eq!(first.y, 5000);
    change(&mut rt, |s| {
        s.overlay_displays(vec![main.clone(), portrait.clone()])
    });
    click(&mut rt, "overlay/edit-screen/1");
    let [_, _, w, h] = rt.presented("overlay/canvas").unwrap().0;
    assert!(w < h);
    assert_eq!(position(&rt).y, 10000);
    let (x, y) = rt.find("overlay/resize/Layer/1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 40., y - 22.);
    rt.pointer_up(x + 40., y - 22.);
    settle(&mut rt);
    let second = position(&rt);
    assert!(second.width_percent > first.width_percent);
    assert_eq!(second.display, DisplayChoice::Cursor);
    click(&mut rt, "overlay/view/Keys");
    click(&mut rt, "overlay/view/Layer");
    assert_eq!(position(&rt), second);
    click(&mut rt, "overlay/edit-screen/0");
    assert_eq!(position(&rt), first);
    click(&mut rt, "overlay/edit-screen/1");
    let (x, y) = rt.find("overlay/place/Layer").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 82.);
    settle(&mut rt);
    assert_ne!(position(&rt), second);
    change(&mut rt, |s| s.overlay_displays(vec![main.clone()]));
    rt.pointer_up(x, y - 82.);
    settle(&mut rt);
    assert_eq!(position(&rt), first);
    portrait.id = Some(rune::DisplayId::from_raw(5));
    portrait.scale = 1.5;
    change(&mut rt, |s| {
        s.overlay_displays(vec![portrait.clone(), main.clone()])
    });
    assert_eq!(position(&rt), second);
    click(&mut rt, "overlay/reset");
    assert_eq!(position(&rt).width_percent, 40);
    click(&mut rt, "overlay/edit-screen/1");
    assert_eq!(position(&rt), first);
    click(&mut rt, "overlay/edit-screen/0");
    click(&mut rt, "overlay/defaults");
    click(&mut rt, "overlay/edit-screen/1");
    assert_eq!(position(&rt).y, 10000);
}

#[test]
fn pinned_views_and_followers_share_the_canvas_for_the_screen_being_edited() {
    let mut rt = sized(State::new(), (1520., 1024.));
    click(&mut rt, "overlay-settings");
    change(&mut rt, |s| s.overlay_displays(monitors().into()));
    click(&mut rt, "overlay/monitor/0");
    click(&mut rt, "overlay/view/Speed");
    click(&mut rt, "overlay/edit-screen/1");
    assert!(rt.find("overlay/place/Layer").is_none());
    assert!(rt.find("overlay/place/Keys").is_some());
    click(&mut rt, "overlay/monitor/1");
    click(&mut rt, "overlay/place/Keys");
    assert_eq!(rt.state.manager.desktop.editing(View::Keys), Some(1));
    click(&mut rt, "overlay/edit-screen/0");
    assert!(rt.find("overlay/place/Layer").is_some());
    assert!(rt.find("overlay/place/Speed").is_none());
}
