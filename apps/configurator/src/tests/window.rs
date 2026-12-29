use super::*;

#[test]
fn title_bar_drags_and_controls_stay_active_over_settings() {
    for (width, panel) in [(320., "app-settings"), (1360., "overlay-settings")] {
        let mut rt = sized(State::new(), (width, 720.));
        click(&mut rt, panel);
        let (x, y) = rt.find("window-title").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 10., y);
        assert_eq!(rt.take_titlebar_action(), Some(rune::TitlebarAction::Drag));
        rt.pointer_up(x + 10., y);
        settle(&mut rt);

        click(&mut rt, "window-minimise");
        assert!(rt.host.minimize.field());
        click(&mut rt, "window-maximise");
        assert!(rt.take_toggle_maximized());
        rt.set_maximized(true);
        settle(&mut rt);
        click(&mut rt, "window-maximise");
        assert!(rt.take_toggle_maximized());
        click(&mut rt, "window-tray");
        assert!(rt.take_titlebar_action().is_none());
        assert!(rt.take_shell_request().is_none());
        assert!(rt.state.ui.desktop_panel.is_some());

        rt.state.manager.startup.close_to_tray = true;
        click(&mut rt, "window-close");
        assert!(rt.take_shell_request().is_none());
        rt.state.manager.startup.close_to_tray = false;
        click(&mut rt, "window-close");
        assert_eq!(rt.take_shell_request(), Some(rune::Shell::Quit));
    }
}

#[test]
fn full_screen_uses_the_whole_window() {
    let mut rt = sized(connected(), (960., 720.));
    let y = rt.find("nav/Home").unwrap().1;
    rt.set_full_screen(true);
    settle(&mut rt);
    assert!(rt.find("window-bar").is_none());
    assert_eq!(
        y - rt.find("nav/Home").unwrap().1,
        crate::ui::window::TITLEBAR.height()
    );
}
