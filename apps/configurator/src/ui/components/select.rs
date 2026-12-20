//! The numbered selector in a page header: a box showing the current entry that opens a list.

use crate::app::State;
use crate::ui::theme::{self, Palette};
use rune::{Align, El, Shape, Side, col, el, row, text};

fn chevrons(p: &Palette) -> El {
    el().size(12.0, 16.0).shape(Shape::new().stroke_svg(
        "M3 6 6 3 9 6M3 10 6 13 9 10",
        1.2,
        rune::LineCap::Round,
        p.muted,
    ))
}

/// The closed box. `key` names it for the list to anchor to.
pub fn trigger(p: &Palette, key: &str, number: usize, kind: &str, name: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(kind)
        .focusable(true)
        .w(240.0)
        .h(42.0)
        .px(10.0)
        .gap(12.0)
        .items_center()
        .radius(theme::RADIUS)
        .on_press(|s: &mut State| s.ui.menu = !s.ui.menu)
        .child(
            el().w(30.0).child(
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
pub fn list(
    p: &Palette,
    anchor: &str,
    entries: Vec<(String, String, bool)>,
    choose: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let mut items = col()
        .key("menu")
        .w(280.0)
        .padding(4.0)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .border(1.0, p.line)
        .anchored(anchor, Side::Bottom, Align::Start, 6.0);
    for (i, (key, label, current)) in entries.into_iter().enumerate() {
        let choose = choose.clone();
        items = items.child(
            row()
                .key(key)
                .role("option")
                .label(label.clone())
                .focusable(true)
                .w_full()
                .h(33.0)
                .px(14.0)
                .items_center()
                .radius(3.0)
                .fill(if current {
                    p.accent
                } else {
                    p.accent.alpha(0.0)
                })
                .hover_fill(if current { p.accent } else { p.chip_hover })
                .on_press(move |s: &mut State| {
                    s.ui.menu = false;
                    choose(s, i);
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
                })),
        );
    }
    el().raise()
        .pin(Some(0.0), Some(0.0), None, None)
        .child(
            el().key("menu-backdrop")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .anchored_backdrop(anchor)
                .on_press(|s: &mut State| s.ui.menu = false),
        )
        .child(items)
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
    let mut out = row()
        .h(44.0)
        .pr(if tools.is_empty() { 0.0 } else { 4.0 })
        .gap(4.0)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.sidebar.alpha(0.2))
        .border(1.0, if s.ui.menu { p.accent } else { p.line })
        .child(trigger(p, key, current.map_or(0, |i| i + 1), kind, &name));
    for tool in tools {
        out = out.child(tool);
    }
    if s.ui.menu && !entries.is_empty() {
        out = out.child(list(p, key, entries, choose));
    }
    out
}
