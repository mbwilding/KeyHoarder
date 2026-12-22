//! The numbered selector in a page header: a box showing the current entry that opens a list.

use crate::app::State;
use crate::ui::theme::{self, Palette};
use rune::{Align, El, Shape, Side, col, el, row, text};

pub(super) fn chevrons(p: &Palette) -> El {
    el().size(12.0, 16.0).shape(Shape::new().stroke_svg(
        "M3 6 6 3 9 6M3 10 6 13 9 10",
        1.2,
        rune::LineCap::Round,
        p.muted,
    ))
}

/// The closed box. `key` names it for the list to anchor to.
fn trigger(p: &Palette, key: &str, number: usize, kind: &str, name: &str, tool_count: usize) -> El {
    row()
        .key(key)
        .role("button")
        .label(kind)
        .focusable(true)
        .w(match crate::ui::room() {
            room if room < crate::ui::TOOLS_INLINE => {
                (room - 4.0 - tool_count as f32 * 40.0).clamp(84.0, 240.0)
            }
            room => (168.0 + room - crate::ui::TOOLS_INLINE).min(240.0),
        })
        .h(42.0)
        .px(if crate::ui::room() < 360. { 4. } else { 10. })
        .gap(if crate::ui::room() < 360. { 2. } else { 12. })
        .items_center()
        .radius(theme::RADIUS)
        .hover_fill(p.surface_hover())
        .on_press(|s: &mut State| {
            if s.ui.menu {
                s.close_selector();
            } else {
                s.ui.menu = true;
            }
        })
        .child(
            el().w(if crate::ui::room() < 360. { 24. } else { 30. })
                .child(
                    text(if number == 0 {
                        "#".into()
                    } else {
                        format!("#{number}")
                    })
                    .font(theme::TOOL)
                    .color(p.muted),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .child(text(kind).font(theme::TINY).color(p.muted))
                .child(text(name).font(theme::TOOL).color(p.text).truncate()),
        )
        .child(chevrons(p))
}

/// The open list under the box keyed `anchor`. `entries` are element key, label and whether
/// it is the current one; `choose` gets the index.
fn list(
    p: &Palette,
    anchor: &str,
    entries: Vec<(String, String, bool)>,
    choose: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let mut items = menu(p, anchor, 280.);
    for (i, (key, label, current)) in entries.into_iter().enumerate() {
        let choose = choose.clone();
        items = items.child(
            option(p, i, key, label, current, move |s| choose(s, i))
                .w_full()
                .h(33.0),
        );
    }
    items
}

pub fn menu(p: &Palette, anchor: &str, width: f32) -> El {
    col()
        .key("menu")
        .w(crate::ui::room().min(width))
        .padding(4.0)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .border(1.0, p.line)
        .anchored(anchor, Side::Bottom, Align::Start, 6.0)
}

pub fn option(
    p: &Palette,
    i: usize,
    key: String,
    label: String,
    current: bool,
    choose: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key)
        .role("option")
        .label(label.clone())
        .focusable(true)
        .grow(1.)
        .shrink()
        .px(14.0)
        .items_center()
        .radius(3.0)
        .fill(if current {
            p.selected
        } else {
            p.accent.alpha(0.0)
        })
        .hover_fill(p.option_hover(current))
        .on_press(move |s: &mut State| {
            s.close_selector();
            choose(s);
        })
        .child(
            el().grow(1.0).shrink().child(
                text(format!("#{}. {label}", i + 1))
                    .font(theme::STRONG)
                    .color(if current { p.text } else { p.soft })
                    .truncate(),
            ),
        )
        .child(el().size(16.0, 16.0).shape(if current {
            Shape::new()
                .stroke_svg("M3 8.5 6.5 12 13 4.5", 1.6, rune::LineCap::Round, p.text)
                .view_box(16.0, 16.0)
        } else {
            Shape::new()
        }))
}

const MENUS: rune::OverlayTarget = rune::OverlayTarget::new("menus");

pub fn overlays() -> El {
    el().key("menus")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .overlay_target(MENUS)
}

pub fn dropdown(trigger: El, items: Option<El>, dismiss: fn(&mut State)) -> El {
    let root = el().child(trigger);
    let Some(items) = items else { return root };
    root.on_focus_within_change(move |s: &mut State, within, _| {
        if !within {
            dismiss(s);
        }
    })
    .on_escape(move |s: &mut State, _| dismiss(s))
    .portal(MENUS, items)
}

/// The box with its tools inside and, while open, its list.
#[allow(clippy::too_many_arguments)]
pub fn boxed(
    s: &State,
    p: &Palette,
    key: &str,
    kind: &str,
    current: Option<usize>,
    entries: Vec<(String, String, bool)>,
    choose: impl Fn(&mut State, usize) + Clone + 'static,
    tools: Vec<El>,
) -> El {
    let name = current
        .and_then(|i| entries.get(i))
        .map_or("None", |e| e.1.as_str())
        .to_owned();
    let items = (s.ui.menu && !entries.is_empty()).then(|| list(p, key, entries, choose));
    selector(
        p,
        key,
        kind,
        (current.map_or(0, |i| i + 1), &name),
        items,
        tools,
    )
}

pub fn selector(
    p: &Palette,
    key: &str,
    kind: &str,
    (number, name): (usize, &str),
    items: Option<El>,
    tools: Vec<El>,
) -> El {
    let mut out = row()
        .h(44.0)
        .pr(if tools.is_empty() { 0.0 } else { 4.0 })
        .gap(4.0)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.sidebar.alpha(0.2))
        .border(1.0, if items.is_some() { p.accent } else { p.line })
        .child(dropdown(
            trigger(p, key, number, kind, name, tools.len()),
            items,
            State::close_selector,
        ));
    for tool in tools {
        out = out.child(tool);
    }
    out
}
