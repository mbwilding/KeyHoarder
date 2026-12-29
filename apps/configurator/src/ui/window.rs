use super::{
    components::{Icon, nav},
    theme::{self, Palette},
};
use crate::app::State;
use rune::{Cx, El, Titlebar, Tx, el, row, text};

pub(crate) const TITLEBAR: Titlebar = Titlebar::new(36.).own_frame(true).controls(false);

pub(super) fn height(cx: &Cx<State>) -> f32 {
    if cx.is_full_screen() {
        0.
    } else {
        TITLEBAR.height()
    }
}

pub(super) fn bar(s: &State, p: &Palette, maximised: bool) -> El {
    let height = TITLEBAR.height();
    let button = |key: &str, label: &'static str, glyph: El| {
        row()
            .key(key)
            .size(42., height)
            .center()
            .role("button")
            .label(label)
            .help(label)
            .focusable(true)
            .press_on_return()
            .hover_fill(p.tool_hover)
            .child(glyph)
    };
    let square = || el().size(10., 10.).radius(1.).border(1., p.soft);
    let (label, glyph) = if maximised {
        (
            tr!("window.restore"),
            el().size(13., 13.)
                .child(square().absolute(3., 0.))
                .child(square().absolute(0., 3.).fill(p.page)),
        )
    } else {
        (tr!("window.maximise"), square())
    };
    let close = if s.manager.startup.close_to_tray {
        tr!("devices.close_to_tray")
    } else {
        tr!("ui.close")
    };
    row()
        .key("window-bar")
        .absolute(0., 0.)
        .w_full()
        .h(height)
        .modal_exempt(true)
        .window_drag()
        .fill(p.page)
        .items_center()
        .pl(12.)
        .child(
            row()
                .key("window-title")
                .grow(1.)
                .shrink()
                .min_w(0.)
                .items_center()
                .gap(8.)
                .child(nav::logo(p, 18., false))
                .child(
                    text(crate::brand::NAME)
                        .font(theme::SMALL)
                        .color(p.soft)
                        .truncate(),
                ),
        )
        .child(
            button(
                "window-tray",
                tr!("devices.hide_to_tray"),
                Icon::Tray.draw(p.soft, 17.),
            )
            .on_press(State::hide_to_tray),
        )
        .child(el().size(1., 14.).fill(p.line))
        .child(
            button(
                "window-minimise",
                tr!("window.minimise"),
                el().size(11., 1.).fill(p.soft),
            )
            .on_press(|_: &mut State, tx: &mut Tx| tx.minimize()),
        )
        .child(
            button("window-maximise", label, glyph)
                .on_press(|_: &mut State, tx: &mut Tx| tx.toggle_maximized()),
        )
        .child(
            button("window-close", close, Icon::Close.draw(p.soft, 19.))
                .hover_fill(p.bad.alpha(0.35))
                .on_press(State::close_window),
        )
}
