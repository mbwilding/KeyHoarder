//! Buttons, chips, switches, sliders and text fields.

use crate::app::State;
use crate::ui::theme::{self, Palette};
use rune::{El, Phase, TextEdit, col, el, row, text, text_input};

fn pressable(base: El, key: String, label: &str, enabled: bool) -> El {
    base.key(key)
        .role("button")
        .label(label)
        .focusable(enabled)
        .disabled(!enabled)
}

/// The main call to action, in the brand gradient.
pub fn primary(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let b = pressable(el(), key.into(), label, enabled)
        .px(16.0)
        .h(42.0)
        .center()
        .radius(theme::RADIUS)
        .child(
            text(label)
                .font(theme::STRONG)
                .color(if enabled { p.text } else { p.nav }),
        );
    if enabled {
        b.linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0.0, p.pink), (1.0, p.violet)],
        )
        .hover_brightness(1.15)
        .on_press(action)
    } else {
        b.linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, p.gray), (1.0, p.line)])
    }
}

pub fn outline(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let b = pressable(el(), key.into(), label, enabled)
        .px(16.0)
        .h(42.0)
        .center()
        .radius(theme::RADIUS)
        .border(1.0, if enabled { p.faint } else { p.line })
        .child(
            text(label)
                .font(theme::STRONG)
                .color(if enabled { p.text } else { p.faint }),
        );
    if enabled {
        b.hover_fill(p.chip).on_press(action)
    } else {
        b
    }
}

/// A smaller outlined button for a page header.
/// The icon a header tool shows in place of its label.
fn tool_icon(label: &str) -> Option<&'static str> {
    Some(match label {
        "Expand keyboard" => "M9 4H4v5M15 4h5v5M4 15v5h5M20 15v5h-5",
        "Exit keyboard view" => "M4 9h5V4M15 4v5h5M4 15h5v5M20 15h-5v5",
        "Back to keyboard" => "M19 12H5l6-6M5 12l6 6",
        "Rename" => "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3",
        "Copy from" | "Clone" => "M9 9h10v10H9zM5 15V5h10",
        "Clear" | "Delete" => "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10 11v6M14 11v6",
        "New" => "M12 5v14M5 12h14",
        _ => return None,
    })
}

pub fn tool(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let ink = if enabled { p.text } else { p.faint };
    let b = pressable(el(), key.into(), label, enabled)
        .h(36.0)
        .center()
        .radius(theme::RADIUS);
    let b = match tool_icon(label) {
        Some(path) => {
            let b = b.w(36.0).help(label).child(
                el().size(22.0, 22.0).shape(
                    rune::Shape::new()
                        .stroke_svg(path, 1.5, rune::LineCap::Round, ink)
                        .view_box(24.0, 24.0),
                ),
            );
            if label == "New" && enabled {
                b.fill(p.sidebar.alpha(0.5))
                    .border_gradient(2.0, p.pink, p.violet)
            } else {
                b.fill(p.gray.alpha(0.35))
            }
        }
        None => b
            .px(12.0)
            .border(1.0, p.line)
            .fill(p.sidebar.alpha(0.2))
            .child(text(label).font(theme::TOOL).color(ink)),
    };
    if enabled {
        b.hover_fill(p.chip).on_press(action)
    } else {
        b
    }
}

/// A label with a tick box, as in the shortcut row of the key picker.
pub fn check(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    on: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let name = text(label)
        .font(theme::STRONG)
        .color(if enabled { p.text } else { p.faint });
    check_with(p, key, label, name, on, enabled, action)
}

/// A tick box whose visible label is `shown`, such as an icon; `label` names it for readers.
pub fn check_with(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    shown: El,
    on: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let tick = if on {
        rune::Shape::new().stroke_svg("M4 9 7.5 12.5 14 5", 2.0, rune::LineCap::Round, p.text)
    } else {
        rune::Shape::new()
    };
    let b = pressable(row(), key.into(), label, enabled)
        .gap(6.0)
        .items_center()
        .h(36.0)
        .px(4.0)
        .radius(theme::RADIUS)
        .checked(on)
        .child(shown)
        .child(
            el().size(18.0, 18.0)
                .radius(3.0)
                .fill(if on { p.accent } else { p.sidebar.alpha(0.3) })
                .border(1.0, if on { p.accent_soft } else { p.faint })
                .shape(tick),
        );
    if enabled {
        b.hover_fill(p.chip).on_press(action)
    } else {
        b
    }
}

/// A selectable chip, as used for options and key choices.
pub fn chip(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let shown = text(label).font(theme::BODY).color(if !enabled {
        p.faint
    } else if selected {
        p.text
    } else {
        p.soft
    });
    chip_with(p, key, label, shown, selected, enabled, action)
}

/// A chip that shows `shown` in place of its label.
pub fn chip_with(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    shown: El,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let b = pressable(el(), key.into(), label, enabled)
        .px(12.0)
        .py(7.0)
        .radius(theme::RADIUS)
        .fill(if selected { p.accent } else { p.chip })
        .child(shown);
    if enabled {
        b.hover_fill(if selected { p.accent } else { p.chip_hover })
            .on_press(action)
    } else {
        b
    }
}

pub fn switch(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    on: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let knob = el()
        .size(16.0, 16.0)
        .radius(8.0)
        .fill(if on { p.text } else { p.faint });
    pressable(row(), key.into(), label, true)
        .size(40.0, 22.0)
        .radius(11.0)
        .padding(3.0)
        .fill(if on { p.accent } else { p.line })
        .checked(on)
        .on_press(action)
        .child(el().grow(if on { 1.0 } else { 0.0 }))
        .child(knob)
}

pub fn follow(p: &Palette, on: bool) -> El {
    let ink = if on { p.text } else { p.muted };
    let eye = rune::Shape::new()
        .stroke_svg(
            "M2 12Q12 -2 22 12Q12 26 2 12Z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
            1.7,
            rune::LineCap::Round,
            ink,
        )
        .view_box(24., 24.);
    pressable(el(), "follow".into(), "Follow", true)
        .checked(on)
        .size(36., 36.)
        .center()
        .radius(theme::RADIUS)
        .fill(if on { p.accent } else { p.gray.alpha(0.35) })
        .hover_brightness(1.15)
        .child(el().size(22., 22.).shape(eye))
        .on_press(State::toggle_follow)
        .help(if on {
            "Follow is on. Layer changes sync both ways. Click to browse independently."
        } else {
            "Follow is off. Click to show the active layer and sync both ways."
        })
}

/// A slider. `set` receives the position in `0.0..=1.0` while dragging.
pub fn slider(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    fraction: f32,
    set: impl Fn(&mut State, f32) + 'static,
    step: impl Fn(&mut State, i32) + 'static,
) -> El {
    let fraction = fraction.clamp(0.0, 1.0);
    let track = row()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .items_center()
        .fill(p.line)
        .child(el().w_frac(fraction).h(6.0).radius(3.0).fill(p.accent))
        .child(
            el().size(16.0, 16.0)
                .ml(-8.0)
                .radius(8.0)
                .fill(p.card)
                .border(2.5, p.accent_soft),
        );
    row()
        .key(key.into())
        .role("slider")
        .label(label)
        .focusable(true)
        .range_value(f64::from(fraction), 0.0, 1.0)
        .grow(1.0)
        .min_w(120.0)
        .h(22.0)
        .items_center()
        .on_drag(
            move |s: &mut State, drag: &mut rune::Drag, _: &mut rune::Tx| {
                if matches!(drag.phase, Phase::Down | Phase::Move | Phase::Up) && drag.w > 0.0 {
                    set(s, (drag.x / drag.w).clamp(0.0, 1.0));
                }
            },
        )
        .on_step(move |s: &mut State, by: i32, _: &mut rune::Tx| step(s, by))
        .child(track)
}

pub fn field(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    edit: &TextEdit,
    width: f32,
    bind: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
    submit: impl Fn(&mut State) + 'static,
) -> El {
    text_input(edit, theme::BODY)
        .key(key.into())
        .label(label)
        .placeholder(label, p.faint)
        .color(p.text)
        .w(width)
        .px(10.0)
        .py(8.0)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .border(1.0, p.line)
        .on_edit(bind)
        .on_submit(move |s: &mut State, _: &mut rune::Tx| submit(s))
}

/// A caption above a control.
pub fn labelled(p: &Palette, label: &str, control: El) -> El {
    col()
        .gap(6.0)
        .child(text(label).font(theme::SMALL).color(p.muted))
        .child(control)
}

/// A usage bar with a caption such as `12 / 70`.
pub fn meter(p: &Palette, label: &str, used: usize, total: usize) -> El {
    let fraction = if total == 0 {
        0.0
    } else {
        (used as f32 / total as f32).clamp(0.0, 1.0)
    };
    let fill = if fraction > 0.99 {
        p.bad
    } else if fraction > 0.95 {
        p.warn
    } else {
        p.good
    };
    let lit = (fraction * 14.0).ceil() as usize;
    let mut ticks = row().gap(2.0).items_center();
    for i in 0..14 {
        ticks =
            ticks.child(
                el().size(2.0, 10.0)
                    .radius(1.0)
                    .fill(if i < lit { fill } else { p.line }),
            );
    }
    col()
        .h(44.0)
        .px(12.0)
        .gap(3.0)
        .justify_center()
        .radius(4.0)
        .border(1.0, p.line)
        .help(format!("{used} of {total}"))
        .child(text(label).font(theme::TINY).color(p.text))
        .child(
            row().gap(8.0).items_center().child(ticks).child(
                text(format!("{:.0}%", fraction * 100.0))
                    .font(theme::TINY)
                    .color(p.text),
            ),
        )
}
