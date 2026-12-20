//! Views. The shell is a header with the navigation and the page; pages are built from the parts
//! in [`components`].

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
const MARGIN: f32 = 16.0;
const SIDE: f32 = 42.0;
const TOP: f32 = 20.0;
/// Below this window width the views stack their panels, as on a phone.
const NARROW: f32 = 760.0;

static ROOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The width the page has, as of the frame being built.
pub fn room() -> f32 {
    f32::from_bits(ROOM.load(std::sync::atomic::Ordering::Relaxed))
}

/// Whether the window is narrow enough that panels stack.
pub fn narrow() -> bool {
    room() + 24.0 < NARROW
}

/// The header: navigation, the page's own selectors, then the keyboard's state and the save.
pub fn header(s: &State, p: &Palette, tools: El) -> El {
    let mut right = row()
        .gap(12.0)
        .items_center()
        .flex_wrap()
        .max_w(room() - 32.0)
        .child(nav::status(s, p));
    if s.pending > 0 {
        right = right.child(text("Working").font(theme::SMALL).color(p.muted));
    }
    if let Some(kb) = s
        .ready()
        .filter(|_| !matches!(s.page, Page::Devices | Page::Firmware))
    {
        right = right
            .child(controls::outline(
                p,
                "discard",
                if narrow() {
                    "Discard"
                } else {
                    "Discard changes"
                },
                kb.dirty && s.baseline.is_some() && !s.saving && !s.loading,
                State::discard,
            ))
            .child(controls::primary(
                p,
                "save",
                match (s.saving, narrow()) {
                    (true, _) => "Saving",
                    (false, true) => "Save",
                    (false, false) => "Save changes",
                },
                kb.dirty && !s.saving,
                State::save,
            ));
    }
    row()
        .w_full()
        .min_h(HEADER)
        .px(16.0)
        .py(10.0)
        .gap(if narrow() { 10.0 } else { 18.0 })
        .flex_wrap()
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.faint.alpha(0.15))
        .child(nav::bar(s, p))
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
        Page::Preferences => pages::preferences::view(s, p),
        Page::Firmware => pages::firmware::view(s, p),
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = theme::dark();
    let side = if cx.window_width() < NARROW {
        12.0
    } else {
        SIDE
    };
    let space = Space {
        width: cx.window_width() - 2.0 * side,
        height: cx.window_height() - 2.0 * TOP,
    };
    ROOM.store(space.width.to_bits(), std::sync::atomic::Ordering::Relaxed);
    let mut root = row()
        .w_full()
        .h_full()
        .fill(p.page)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(620.0)
                .gradient(p.glow, p.page),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .h_full()
                .min_h(0.0)
                .px(side)
                .py(TOP)
                .gap(12.0)
                .child(page(s, &p, &space))
                .child(notice(s, &p)),
        );
    if let Some(dialog) = pages::layout::dialog(s, &p) {
        root = root.child(dialog);
    }
    root
}
