//! Views. The shell is a header with the navigation and the page; pages are built from the parts
//! in [`components`].

pub mod components;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod overlay;
#[cfg(not(target_arch = "wasm32"))]
pub use overlay::overlay_snapshot;
pub mod pages;
pub mod theme;

use crate::app::{Page, State};
use components::{controls, keyboard, nav, surface};
use rune::{Cx, El, col, el, row, text};
use theme::Palette;

/// Room for the page content, from the window size.
pub struct Space {
    pub width: f32,
    pub height: f32,
}

const HEADER: f32 = 64.0;
const COMPACT_HEADER: f32 = 1120.;
const INLINE_HEADER: f32 = 672.;
const SMALL_HEADER: f32 = 860.;
const TWO_ROWS: f32 = 336.;
const TOOLS_INLINE: f32 = 1260.0;
const MARGIN: f32 = 16.0;
const SIDE: f32 = 42.0;
const TOP: f32 = 20.0;
/// Below this window width the views stack their panels, as on a phone.
const NARROW: f32 = 760.0;

thread_local! { static ROOM: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) }; }

/// The width the page has, as of the frame being built.
pub fn room() -> f32 {
    ROOM.get()
}

/// Whether the window is narrow enough that panels stack.
pub fn narrow() -> bool {
    room() + 24.0 < NARROW
}

/// The header: navigation, the page's own selectors, then the keyboard's state and the save.
fn header(s: &State, p: &Palette, tools: Option<El>, available: f32) -> (El, f32) {
    let touch = room() < COMPACT_HEADER;
    let compact = room() < SMALL_HEADER;
    let inset = if touch { 8. } else { 16. };
    let mut right = row()
        .gap(if compact { 6. } else { 12. })
        .items_center()
        .flex_wrap()
        .max_w(room() - 2. * inset);
    // Reserve space for the progress label while idle.
    right = right.children((!touch).then(|| {
        text(tr!("ui.working"))
            .font(theme::SMALL)
            .color(if s.pending > 0 {
                p.muted
            } else {
                p.muted.alpha(0.0)
            })
    }));
    right = right.child(nav::status(s, p));
    let separate = touch && room() < INLINE_HEADER && tools.is_some();
    let short_labels = touch && !(separate && room() >= 480.);
    if let Some(kb) = s.ready() {
        let size = |button: El| {
            if separate {
                button.flex_basis(0.).grow(1.).px(4.)
            } else if compact {
                button.px(6.)
            } else if touch {
                button.px(12.)
            } else {
                button
            }
        };
        right = right
            .child(size(controls::outline(
                p,
                "discard",
                if short_labels {
                    tr!("ui.discard")
                } else {
                    tr!("ui.discard_changes")
                },
                kb.dirty && s.baseline.is_some() && !s.saving && !s.discarding,
                State::discard,
            )))
            .child(
                size(controls::primary(
                    p,
                    "save",
                    if short_labels {
                        tr!("ui.save")
                    } else {
                        tr!("ui.save_changes")
                    },
                    kb.dirty && !s.saving && !s.discarding && !s.pending_chord_result(),
                    State::save,
                ))
                .min_w(if touch { 60. } else { 0. })
                .help(if s.pending_chord_result() {
                    tr!("ui.apply_or_cancel_the_chord_result_before")
                } else {
                    tr!("ui.save_changes_to_the_keyboard")
                }),
            );
    }
    if touch {
        let width = if room() < TWO_ROWS {
            room() - 2. * inset
        } else if tools.is_none() {
            (room() - 290.).min(360.)
        } else {
            let remaining = if separate { room() } else { room() - 280. };
            (remaining * 0.5 + 66.).min(360.)
        };
        let nav = nav::bar(s, p, available, width);
        let top = row().w_full().items_center().gap(6.).justify_between();
        let rows = col().w_full().gap(6.);
        let (rows, height) = if separate && room() < TWO_ROWS {
            (
                rows.child(nav.w_full())
                    .children(tools)
                    .child(right.w_full()),
                154.,
            )
        } else {
            let top = top.child(nav.w(width)).children(
                tools.map(|selector| selector.flex_basis(0.).grow(1.).min_w(0.).max_w(240.)),
            );
            if separate {
                (rows.child(top).child(right.w_full()), 108.)
            } else {
                (rows.child(top.child(right)), 60.)
            }
        };
        return (
            p.header()
                .w_full()
                .h(height)
                .padding(8.)
                .items_center()
                .radius(theme::RADIUS)
                .child(rows),
            height,
        );
    }
    (
        p.header()
            .w_full()
            .min_h(HEADER)
            .px(inset)
            .py(10.0)
            .gap(10.)
            .flex_wrap()
            .items_center()
            .radius(theme::RADIUS)
            .child(nav::bar(s, p, available, room()))
            .child(
                row()
                    .grow(1.0)
                    .shrink()
                    .gap(10.0)
                    .items_center()
                    .children(tools),
            )
            .child(right),
        HEADER,
    )
}

fn installing(s: &State) -> bool {
    s.page == Page::Firmware
        && s.ready().is_none()
        && (s.install.target.is_some() || s.flash == crate::app::Flash::Idle)
}

fn page(s: &State, p: &Palette, space: &Space) -> El {
    if installing(s) {
        return pages::firmware::first_install(s, p);
    }
    if s.is_reading() {
        return col()
            .grow(1.)
            .w_full()
            .center()
            .child(el().w_full().max_w(480.).child(surface::reading(p, s)));
    }
    if s.ready().is_some() {
        pages::layout::view(s, p, space)
    } else {
        pages::devices::view(s, p, space.height)
    }
}

fn dismiss(s: &mut State) {
    if !s.flash.busy() {
        s.go(if s.ready().is_some() {
            Page::Layout
        } else {
            Page::Devices
        });
    }
}

fn overlay(s: &State, p: &Palette, space: &Space) -> Option<El> {
    if installing(s) {
        return None;
    }
    let (max_w, max_h) = match s.page {
        Page::Devices => return pages::devices::details(s, p, space.height),
        Page::Layout => return None,
        Page::Preferences if s.ready().is_some() => (1030., 1200.),
        Page::Preferences => return None,
        Page::Firmware => (800., 620.),
    };
    let padding = if narrow() {
        10.
    } else if space.height < 700. {
        14.
    } else {
        20.
    };
    let width = space.width.min(max_w);
    let height = space.height.min(max_h);
    let dialog = if s.page == Page::Preferences {
        col().h(height)
    } else {
        col().max_h(height)
    };
    let old = ROOM.replace((width - 2. * padding).max(1.));
    let body = match s.page {
        Page::Preferences => pages::preferences::view(s, p, height),
        Page::Firmware => pages::firmware::view(s, p),
        Page::Layout | Page::Devices => unreachable!(),
    };
    let close = if s.ready().is_some() {
        "nav/Layout"
    } else {
        "nav/Devices"
    };
    let title = if s.ready().is_some() && width >= 520. {
        format!("{}  ·  {}", s.page.title(), s.session_name())
    } else {
        s.page.title().into()
    };
    let header = row()
        .items_center()
        .gap(10.)
        .child(nav::page_icon(s.page).badge(p, 32.))
        .child(
            text(title)
                .font(if width < 420. {
                    theme::HEADING
                } else {
                    theme::TITLE
                })
                .color(p.text)
                .grow(1.)
                .shrink()
                .truncate(),
        );
    ROOM.set(old);
    Some(
        el().key("workspace-scrim")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .center()
            .fill(p.scrim)
            .on_press(dismiss)
            .child(
                dialog
                    .key("workspace-dialog")
                    .w(width)
                    .padding(padding)
                    .gap(12.)
                    .fill(p.page)
                    .border(1., p.line)
                    .radius(14.)
                    .modal(true, dismiss)
                    .on_press(|_: &mut State| {})
                    .child(header.child(controls::outline(
                        p,
                        close,
                        tr!("ui.close"),
                        !s.flash.busy(),
                        dismiss,
                    )))
                    .child(body),
            ),
    )
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Tracking only the locale makes Rune skip web redraws when plain State fields change.
    #[cfg(target_arch = "wasm32")]
    let _pause = rune::tracked::Paused::new();
    let p = s.manager.appearance.for_window(cx);
    #[cfg(target_arch = "wasm32")]
    p.update_browser();
    let side = if s.ui.expanded || cx.window_width() < 1024. {
        12.0
    } else {
        SIDE
    };
    let top = if s.ui.expanded {
        12.
    } else if cx.window_width() < 1024. {
        10.
    } else {
        TOP
    };
    let space = Space {
        width: cx.window_width() - 2.0 * side,
        height: cx.window_height() - 2.0 * top,
    };
    ROOM.set(space.width);
    let mut root = row()
        .instant_changes()
        .on_payload_hover(|s: &mut State, hover, tx| {
            keyboard::KeyDrag::hover(s, hover, None);
            pages::macros::StepDrag::hover(s, hover, None, tx);
        })
        .on_window_focus(|s: &mut State, focused, _| {
            if !focused {
                s.stop_capture();
                s.close_menus();
            }
        })
        .w_full()
        .h_full()
        .fill(p.page)
        .child(p.page_glow())
        .child(
            col()
                .grow(1.0)
                .shrink()
                .h_full()
                .min_h(0.0)
                .px(side)
                .py(top)
                .gap(12.0)
                .child(page(s, &p, &space)),
        );
    if let Some(dialog) = overlay(s, &p, &space) {
        root = root.child(dialog);
    }
    if let Some(dialog) = pages::layout::dialog(s, &p, space.height) {
        root = root.child(dialog);
    }
    root.child(components::notice::view(s, &p, space.width))
        .child(components::select::overlays())
        .children(keyboard::drag_preview(s, &p, cx.window_width()))
        .children(pages::macros::drag_preview(s, &p, cx.window_width()))
}
