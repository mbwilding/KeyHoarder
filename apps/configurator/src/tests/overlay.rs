use super::*;
use crate::app::overlay::{Background, Mode};

#[test]
fn configure_overlay_on_every_virtual_keyboard_without_writing_settings() {
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        let id = state.id;
        state.go_home();
        let mut rt = sized(state, (1360., 1500.));
        click(&mut rt, "app-settings");
        click_visible(&mut rt, "overlay/Always");
        assert_eq!(rt.state.manager.desktop.options.mode, Mode::Always);
        assert!(rt.find("overlay/include-persistent").is_none());
        click_visible(&mut rt, "overlay/Top");
        assert!(rt.state.manager.desktop.options.top);
        click_visible(&mut rt, "overlay/Layers");
        assert!(!rt.state.manager.desktop.options.include_persistent);
        click_visible(&mut rt, "overlay/include-persistent");
        assert!(rt.state.manager.desktop.options.include_persistent);
        click_visible(&mut rt, &format!("overlay/layer/{id}/1"));
        let kb = rt.state.sessions().next().unwrap().ready().unwrap();
        assert_eq!(kb.active_layer, Some(1));
        assert!(!kb.dirty);
        click_visible(&mut rt, "overlay/Shortcut");
        assert_eq!(rt.state.manager.desktop.options.mode, Mode::Shortcut);
        assert!(rt.find("overlay/include-persistent").is_none());
    }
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
fn overlay_width_reaches_the_full_screen() {
    let mut rt = sized(State::new(), (1000., 1600.));
    click(&mut rt, "app-settings");
    click(&mut rt, "overlay/Always");
    let initial = rt.state.manager.desktop.options;
    assert_eq!((initial.width_percent, initial.opacity), (20, 85));
    let [x, y, w, h] = rt.presented("overlay/Width").unwrap().0;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w, y + h / 2.);
    settle(&mut rt);
    let options = rt.state.manager.desktop.options;
    assert_eq!((options.width_percent, options.opacity), (100, 85));
}

#[test]
fn overlay_timing_sliders_and_display_preferences_are_independent() {
    let mut rt = sized(State::new(), (1000., 1600.));
    click(&mut rt, "app-settings");
    assert_eq!(rt.state.manager.desktop.options.mode, Mode::Off);
    click_visible(&mut rt, "overlay/Shortcut");
    let timings = |s: &State| {
        let o = s.manager.desktop.options;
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
            let ([x, y, w, h], _) = rt.presented(&format!("overlay/{label}")).unwrap();
            rt.pointer_down(x + w / 2., y + h / 2.);
            rt.pointer_up(x + w * end, y + h / 2.);
            settle(&mut rt);
        }
        assert_eq!(timings(&rt.state), expected);
    }
    click_visible(&mut rt, "overlay/Primary");
    click_visible(&mut rt, "overlay/focus");
    let o = rt.state.manager.desktop.options;
    assert!(o.primary_display && o.show_focused);
    click_visible(&mut rt, "overlay/Follow Cursor");
    assert!(!rt.state.manager.desktop.options.primary_display);
}

#[test]
fn overlay_background_choices_switch_the_panel_and_picker() {
    let mut rt = sized(State::new(), (1000., 1600.));
    click(&mut rt, "app-settings");
    click_visible(&mut rt, "overlay/Always");
    assert_eq!(
        rt.state.manager.desktop.options.background,
        Background::None
    );
    assert!(rt.find("overlay/background-picker").is_none());
    click_visible(&mut rt, "overlay/custom");
    let colour = rt.state.manager.desktop.options.background;
    assert!(matches!(colour, Background::Custom(_)));
    assert!(rt.find("overlay/background-picker").is_some());
    click_visible(&mut rt, "overlay/theme");
    assert_eq!(
        rt.state.manager.desktop.options.background,
        Background::Theme
    );
    assert!(rt.find("overlay/background-picker").is_none());
    click_visible(&mut rt, "overlay/none");
    assert_eq!(
        rt.state.manager.desktop.options.background,
        Background::None
    );
    click_visible(&mut rt, "overlay/custom");
    assert_eq!(rt.state.manager.desktop.options.background, colour);
}

#[test]
fn shift_slows_overlay_drag_without_jumping_when_modifiers_change() {
    let mut state = State::new();
    state.manager.desktop.options.fade_in_ms = 100;
    let mut rt = sized(state, (1000., 1600.));
    click(&mut rt, "app-settings");
    click(&mut rt, "overlay/Always");
    let [x, y, w, h] = rt.presented("overlay/Fade in").unwrap().0;
    let y = y + h / 2.;
    let fade = |rt: &Runtime<State>| rt.state.manager.desktop.options.fade_in_ms;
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
        click(&mut rt, "app-settings");
        click(&mut rt, "overlay/Always");
        let initial = rt.state.manager.desktop.options;
        let elements = rt.elements();
        let mut left = None;
        for help in [
            tr!("overlay.always_help"),
            tr!("overlay.focus_help"),
            tr!("overlay.display_help"),
            tr!("overlay.position_help"),
            tr!("overlay.width_help"),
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
