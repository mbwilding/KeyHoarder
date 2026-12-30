//! Views. The shell is a header with the navigation and the page; pages are built from the parts
//! in [`components`].

pub mod components;
mod linux;
#[cfg(desktop)]
pub(crate) mod overlay;
mod settings;
#[cfg(desktop)]
pub(crate) mod window;
#[cfg(desktop)]
pub use overlay::{overlay_snapshot, overlay_views_snapshot};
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

const HEADER_ROW: f32 = 44.;
const HEADER_PADDING: f32 = 10.;
const HEADER: f32 = HEADER_ROW + 2. * HEADER_PADDING;
const COMPACT_HEADER: f32 = 1120.;
const INLINE_HEADER: f32 = 672.;
const SMALL_HEADER: f32 = 860.;
const TWO_ROWS: f32 = 336.;
const TOOLS_INLINE: f32 = 1260.0;
const MARGIN: f32 = 16.0;
const SIDE: f32 = 42.0;
const VERTICAL_INSET: f32 = 20.0;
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

fn header_padding() -> f32 {
    if room() < COMPACT_HEADER {
        8.
    } else {
        HEADER_PADDING
    }
}

/// The header: navigation, the page's own selectors, then the keyboard's state and the save.
fn header(s: &State, p: &Palette, tools: Option<El>, available: f32) -> (El, f32) {
    let touch = room() < COMPACT_HEADER;
    let compact = room() < SMALL_HEADER;
    let inset = controls::GUTTER;
    let inner = room() - 2. * inset;
    let mut right = row()
        .gap(if compact { 6. } else { 12. })
        .items_center()
        .flex_wrap()
        .max_w(inner);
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
            inner
        } else if tools.is_none() {
            (inner - 274.).min(360.)
        } else {
            let remaining = if separate { inner } else { inner - 280. };
            (remaining * 0.5 + 66.).min(360.)
        };
        let nav = nav::bar(s, p, available, width, None).h(HEADER_ROW);
        let top = row().w_full().items_center().gap(6.).justify_between();
        let rows = col().w_full().gap(6.);
        let (rows, height) = if separate && room() < TWO_ROWS {
            (
                rows.gap(4.)
                    .child(nav.w_full())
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
                .px(inset)
                .py(header_padding())
                .items_start()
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
            .py(header_padding())
            .gap(10.)
            .flex_wrap()
            .items_center()
            .radius(theme::RADIUS)
            .child(nav::bar(s, p, available, room(), tools).h(HEADER_ROW))
            .child(row().grow(1.0).shrink().gap(10.0).items_center())
            .child(right),
        HEADER,
    )
}

fn installing(s: &State) -> bool {
    s.page == Page::Firmware
        && s.ready().is_none()
        && (s.install.selected() || s.flash == crate::app::Flash::Idle)
}

fn page(s: &State, p: &Palette, space: &Space) -> El {
    if installing(s) {
        return if let Some(session) = s.sessions().next() {
            pages::layout::view(session, p, space)
        } else {
            pages::devices::view(s, p, space.height)
        }
        .inert();
    }
    if s.is_reading() {
        return col()
            .grow(1.)
            .w_full()
            .center()
            .child(el().w_full().max_w(480.).child(surface::reading(p, s)));
    }
    if s.ready().is_some() && !s.ui.choosing_virtual {
        pages::layout::view(s, p, space)
    } else {
        pages::devices::view(s, p, space.height)
    }
}

fn dismiss(s: &mut State) {
    if !s.flash.busy() {
        s.go(Page::Layout);
    }
}

struct Workspace {
    width: f32,
    frame: El,
    icon: components::Icon,
    title: String,
    body: El,
    action: El,
    dismiss: fn(&mut State),
}

fn overlay(s: &State, p: &Palette, space: &Space) -> Option<El> {
    let padding = if narrow() {
        10.
    } else if space.height < 700. {
        14.
    } else {
        20.
    };
    let old = room();
    let close = |key: &'static str, action: fn(&mut State)| {
        controls::outline(p, key, tr!("ui.close"), !s.flash.busy(), action)
    };
    let panel = match s.page {
        _ if let Some(panel) = s.ui.panel => {
            let width = space.width.min(panel.width());
            ROOM.set((width - 2. * padding).max(1.));
            Workspace {
                width,
                frame: col().max_h(space.height),
                icon: panel.icon(),
                title: panel.title().into(),
                body: panel.body(s, p, space.height - 2. * padding - p.button_height() - 14.),
                action: close("settings-close", State::close_panel),
                dismiss: State::close_panel,
            }
        }
        Page::Layout => return pages::devices::details(s, p, space.height),
        Page::Screens => {
            let kb = s.ready()?;
            kb.screens?;
            let width = space.width.min(1030.);
            ROOM.set((width - 2. * padding).max(1.));
            Workspace {
                width,
                frame: col().h(space.height.min(910.)),
                icon: nav::page_icon(Page::Screens),
                title: if width >= 520. {
                    format!("{}  ·  {}", s.page.title(), s.session_name())
                } else {
                    s.page.title().into()
                },
                body: pages::body(p, pages::screens::view(s, p, kb)),
                action: close("nav/Layout", dismiss),
                dismiss,
            }
        }
        Page::Preferences if s.ready().is_none() => return None,
        Page::Firmware if installing(s) => {
            let width = space.width.min(780.);
            ROOM.set((width - 2. * padding).max(1.));
            Workspace {
                width,
                frame: col().max_h(space.height.min(800.)),
                icon: nav::page_icon(Page::Firmware),
                title: tr!("devices.install_firmware").into(),
                body: pages::firmware::first_install(s, p),
                action: pages::firmware::install_navigation(s, p),
                dismiss: pages::firmware::dismiss_install,
            }
        }
        Page::Preferences | Page::Firmware => {
            let preferences = s.page == Page::Preferences;
            let width = space.width.min(if preferences { 1030. } else { 800. });
            let height = space.height.min(if preferences { 1200. } else { 620. });
            ROOM.set((width - 2. * padding).max(1.));
            let (frame, body) = if preferences {
                (col().h(height), pages::preferences::view(s, p, height))
            } else {
                (col().max_h(height), pages::firmware::view(s, p))
            };
            let title = if s.ready().is_some() && width >= 520. {
                format!("{}  ·  {}", s.page.title(), s.session_name())
            } else {
                s.page.title().into()
            };
            Workspace {
                width,
                frame,
                body,
                title,
                icon: nav::page_icon(s.page),
                action: close("nav/Layout", dismiss),
                dismiss,
            }
        }
    };
    ROOM.set(old);
    let header = row()
        .items_center()
        .gap(10.)
        .child(panel.icon.badge(p, 32.))
        .child(
            text(panel.title)
                .font(if panel.width < 420. {
                    theme::HEADING
                } else {
                    theme::TITLE
                })
                .color(p.text)
                .grow(1.)
                .shrink()
                .truncate(),
        );
    Some(
        el().key("workspace-scrim")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .center()
            .fill(p.scrim)
            .on_press(panel.dismiss)
            .child(
                panel
                    .frame
                    .key("workspace-dialog")
                    .w(panel.width)
                    .padding(padding)
                    .gap(12.)
                    .fill(p.page)
                    .border(1., p.line)
                    .radius(14.)
                    .modal(true, panel.dismiss)
                    .on_press(|_: &mut State| {})
                    .child(header.child(panel.action))
                    .child(panel.body),
            ),
    )
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Tracking only the locale makes Rune skip web redraws when plain State fields change.
    #[cfg(not(desktop))]
    let _pause = rune::tracked::Paused::new();
    let p = s.manager.appearance.for_window(cx);
    #[cfg(target_arch = "wasm32")]
    p.update_browser();
    let side = if s.ui.expanded || cx.window_width() < 1024. {
        12.0
    } else {
        SIDE
    };
    let bottom = if s.ui.expanded {
        12.
    } else if cx.window_width() < 1024. {
        10.
    } else {
        VERTICAL_INSET
    };
    #[cfg(desktop)]
    let caption = window::height(cx);
    #[cfg(not(desktop))]
    let caption = 0.;
    let [safe_top, right, safe_bottom, left] = cx.safe_area();
    let safe_bottom = safe_bottom.max(cx.keyboard_inset());
    let top = if caption > 0. { caption + 10. } else { bottom };
    let space = Space {
        width: cx.window_width() - 2.0 * side - left - right,
        height: cx.window_height() - top - bottom - safe_top - safe_bottom,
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
                .pt(top)
                .pb(bottom)
                .gap(12.0)
                .child(page(s, &p, &space)),
        );
    for dialog in [
        overlay(s, &p, &space),
        pages::layout::dialog(s, &p, space.height),
    ]
    .into_iter()
    .flatten()
    {
        root = root.child(dialog.pin(Some(0.), Some(caption), Some(0.), Some(0.)));
    }
    root = root
        .child(components::notice::view(s, &p, space.width))
        .child(components::select::overlays())
        .children(keyboard::drag_preview(s, &p, cx.window_width()))
        .children(pages::macros::drag_preview(s, &p, cx.window_width()));
    #[cfg(desktop)]
    if caption > 0. {
        root = root.child(window::bar(s, &p, cx.is_maximized()));
    }
    if [safe_top, right, safe_bottom, left] == [0.; 4] {
        root
    } else {
        el().w_full()
            .h_full()
            .fill(p.page)
            .pt(safe_top)
            .pr(right)
            .pb(safe_bottom)
            .pl(left)
            .child(root)
    }
}
