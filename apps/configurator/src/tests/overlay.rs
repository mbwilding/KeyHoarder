use super::*;
use crate::app::{PrefsTab, overlay::Mode};

#[test]
fn configure_overlay_on_every_virtual_keyboard_without_writing_settings() {
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        state.go(Page::Preferences);
        let mut rt = runtime(state);
        click(&mut rt, "prefs-tab/Overlay");
        assert_eq!(rt.state.ui.prefs, PrefsTab::Overlay);
        click(&mut rt, "overlay/Always");
        assert_eq!(rt.state.overlay.options.mode, Mode::Always);
        click(&mut rt, "overlay/Top");
        assert!(rt.state.overlay.options.top);
        click(&mut rt, "overlay/Layers");
        click(&mut rt, "overlay/layer/1");
        assert_eq!(rt.state.ready().unwrap().active_layer, Some(1));
        click(&mut rt, "overlay/Shortcut");
        assert_eq!(rt.state.overlay.options.mode, Mode::Shortcut);
        assert!(rt.find("overlay/shortcut").is_none());
        assert!(!rt.state.ready().unwrap().dirty);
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
