//! Views. The shell is a navigation rail, a page header and the page; pages are built from the
//! parts in [`components`].

pub mod components;
pub mod pages;
pub mod theme;

use crate::app::{Link, Page, State};
use components::{controls, nav, surface};
use rune::{Cx, El, col, el, row, text};
use theme::Palette;

/// Room for the page content, from the window size.
pub struct Space {
    pub width: f32,
    pub height: f32,
}

const HEADER: f32 = 64.0;
const MARGIN: f32 = 24.0;

/// The page header: title, the page's own selectors, then the save state.
pub fn header(s: &State, p: &Palette, tools: El) -> El {
    let mut right = row().gap(12.0).items_center();
    if s.pending > 0 {
        right = right.child(text("Working").font(theme::SMALL).color(p.muted));
    }
    if let Some(kb) = s.ready() {
        let state = if s.saving {
            ("Saving", p.warn)
        } else if kb.dirty {
            ("Live, not saved", p.warn)
        } else if kb.save == Some(config_protocol::SaveState::Saved) {
            ("Saved", p.good)
        } else {
            ("No changes", p.muted)
        };
        right = right
            .child(
                text(state.0)
                    .key("save-state")
                    .font(theme::SMALL)
                    .color(state.1),
            )
            .child(controls::outline(
                p,
                "discard",
                "Discard changes",
                kb.dirty && s.baseline.is_some() && !s.saving && !s.loading,
                State::discard,
            ))
            .child(controls::primary(
                p,
                "save",
                if s.saving { "Saving" } else { "Save changes" },
                kb.dirty && !s.saving,
                State::save,
            ));
    }
    row()
        .w_full()
        .min_h(HEADER)
        .px(24.0)
        .py(10.0)
        .gap(24.0)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.faint.alpha(0.15))
        .child(text(s.page.title()).font(theme::TITLE).color(p.text))
        .child(
            row()
                .grow(1.0)
                .shrink()
                .gap(10.0)
                .items_center()
                .child(tools),
        )
        .child(right)
}

fn notice(s: &State, p: &Palette) -> El {
    let Some((tone, line)) = &s.notice else {
        return el();
    };
    row()
        .key("notice")
        .w_full()
        .px(16.0)
        .py(10.0)
        .gap(12.0)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.card)
        .border(1.0, surface::tone_color(p, *tone))
        .child(
            text(line.clone())
                .font(theme::BODY)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(controls::outline(
            p,
            "notice-dismiss",
            "Dismiss",
            true,
            |s: &mut State| s.notice = None,
        ))
}

fn page(s: &State, p: &Palette, space: &Space) -> El {
    if s.loading || matches!(s.link, Link::Connecting) && s.page.needs_keyboard() {
        return col()
            .grow(1.0)
            .gap(MARGIN)
            .child(header(s, p, el()))
            .child(surface::empty(
                p,
                "Reading the keyboard",
                "Loading every setting.",
            ));
    }
    if s.page.needs_keyboard() && s.ready().is_none() {
        return col()
            .grow(1.0)
            .gap(MARGIN)
            .child(header(s, p, el()))
            .child(surface::empty(
                p,
                "No keyboard connected",
                "Connect one in the Keyboard Manager first.",
            ));
    }
    match s.page {
        Page::Devices => pages::devices::view(s, p),
        Page::Layout => pages::layout::view(s, p, space),
        Page::Macros => pages::macros::view(s, p),
        Page::Superkeys => pages::superkeys::view(s, p),
        Page::Combos => pages::combos::view(s, p, space),
        Page::Preferences => pages::preferences::view(s, p),
        Page::Firmware => pages::firmware::view(s, p),
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = theme::dark();
    let space = Space {
        width: cx.window_width() - nav::WIDTH - 2.0 * MARGIN,
        height: cx.window_height() - 2.0 * MARGIN,
    };
    let mut root = row()
        .w_full()
        .h_full()
        .fill(p.page)
        .child(
            el().pin(Some(nav::WIDTH), Some(0.0), Some(0.0), None)
                .h(620.0)
                .gradient(p.glow, p.page),
        )
        .child(nav::rail(s, &p))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .h_full()
                .min_h(0.0)
                .padding(MARGIN)
                .gap(12.0)
                .child(page(s, &p, &space))
                .child(notice(s, &p)),
        );
    if let Some(dialog) = pages::layout::dialog(s, &p) {
        root = root.child(dialog);
    }
    root
}
