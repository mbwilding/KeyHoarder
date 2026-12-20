//! Macro Editor: a timeline of steps and the ways to add them.

use crate::app::{Keyboard, State};
use crate::model::{
    keycode as kc,
    macros::{self, Macro, Step},
};
use crate::ui::components::{controls, picker, select, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{header, pages::body};
use rune::{El, col, el, row, text};

fn step_text(step: &Step) -> (&'static str, String) {
    let key = |code: u16| {
        let legend = kc::describe(code);
        format!("{}{}", legend.top.replace(" /", "/"), legend.label)
    };
    match step {
        Step::Delay(ms) => ("WAIT", format!("{ms} ms")),
        Step::Tap(code) => ("TAP", key(*code)),
        Step::Down(code) => ("PRESS", key(*code)),
        Step::Up(code) => ("RELEASE", key(*code)),
        Step::Other(_) => ("OTHER", "Kept as is".into()),
    }
}

/// What a macro does, shortened for chips.
pub fn summary(program: &Macro) -> String {
    let mut out = String::new();
    for step in program.iter().take(12) {
        match step {
            Step::Tap(code) => out.push_str(&kc::describe(*code).label),
            Step::Delay(_) => out.push('…'),
            _ => {}
        }
        if out.chars().count() > 14 {
            break;
        }
    }
    if out.is_empty() { "Empty".into() } else { out }
}

fn tools(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let any = s.ui.macro_index < kb.macros.len();
    row()
        .gap(10.0)
        .items_center()
        .flex_wrap()
        .shrink()
        .child(select::selector(
            s,
            p,
            "macro-select",
            "Macros",
            any.then_some(s.ui.macro_index),
            kb.macros
                .iter()
                .enumerate()
                .map(|(i, m)| (format!("macro/{i}"), summary(m), i == s.ui.macro_index))
                .collect(),
            |s: &mut State, i| {
                s.ui.macro_index = i;
                s.ui.macro_step = None;
            },
        ))
        .child(controls::tool(
            p,
            "macro-new",
            "New",
            true,
            State::add_macro,
        ))
        .child(controls::tool(
            p,
            "macro-clone",
            "Clone",
            any,
            State::clone_macro,
        ))
        .child(controls::tool(
            p,
            "macro-delete",
            "Delete",
            any,
            State::delete_macro,
        ))
        .child(controls::meter(
            p,
            "Memory",
            macros::used(&kb.macros),
            kb.macro_capacity(),
        ))
}

fn timeline(s: &State, p: &Palette, program: &Macro) -> El {
    let mut steps = row()
        .gap(4.0)
        .flex_wrap()
        .w_full()
        .padding(8.0)
        .min_h(132.0)
        .radius(theme::RADIUS)
        .fill(p.page);
    for (i, step) in program.iter().enumerate() {
        let (kind, what) = step_text(step);
        let chosen = s.ui.macro_step == Some(i);
        let held = matches!(kind, "PRESS" | "RELEASE");
        let ink = if held { p.sidebar } else { p.text };
        steps = steps.child(
            el().pt(if held { 52.0 } else { 0.0 }).child(
                col()
                    .key(format!("step/{i}"))
                    .role("button")
                    .label(format!("Step {}: {kind} {what}", i + 1))
                    .focusable(true)
                    .min_w(96.0)
                    .h(60.0)
                    .px(10.0)
                    .py(6.0)
                    .justify_between()
                    .radius(4.0)
                    .fill(if held { p.warn } else { p.gray })
                    .border(2.0, if chosen { p.text } else { p.gray.alpha(0.0) })
                    .hover_brightness(1.15)
                    .on_press(move |s: &mut State| {
                        s.ui.macro_step = if s.ui.macro_step == Some(i) {
                            None
                        } else {
                            Some(i)
                        };
                    })
                    .child(text(kind).font(theme::TINY).color(ink.alpha(0.75)))
                    .child(text(what).font(theme::STRONG).color(ink)),
            ),
        );
    }
    if program.is_empty() {
        steps = steps.child(surface::note(
            p,
            "This macro has no steps yet. Add some below.",
        ));
    }
    let chosen = s.ui.macro_step.filter(|&i| i < program.len());
    let is_key = chosen.is_some_and(|i| !matches!(program[i], Step::Delay(_) | Step::Other(_)));
    let step = chosen.unwrap_or(0);
    let controls_row = row()
        .gap(8.0)
        .items_center()
        .child(controls::outline(
            p,
            "step-left",
            "Move left",
            chosen.is_some_and(|i| i > 0),
            move |s: &mut State| s.move_step(step, false),
        ))
        .child(controls::outline(
            p,
            "step-right",
            "Move right",
            chosen.is_some_and(|i| i + 1 < program.len()),
            move |s: &mut State| s.move_step(step, true),
        ))
        .child(controls::outline(
            p,
            "step-cycle",
            "Tap / press / release",
            is_key,
            move |s: &mut State| s.cycle_step(step),
        ))
        .child(controls::outline(
            p,
            "step-delete",
            "Delete step",
            chosen.is_some(),
            move |s: &mut State| s.delete_step(step),
        ))
        .child(el().grow(1.0))
        .child(controls::outline(
            p,
            "macro-play",
            "Run on keyboard",
            !program.is_empty(),
            State::play_macro,
        ))
        .child(controls::outline(
            p,
            "macro-clear",
            "Clear macro",
            !program.is_empty(),
            State::clear_macro,
        ));
    let hint = if chosen.is_some() {
        "New steps go after the selected step."
    } else {
        "New steps go at the end. Select a step to move, change or delete it."
    };
    col()
        .gap(12.0)
        .child(steps)
        .child(controls_row)
        .child(text(hint).font(theme::SMALL).color(p.muted))
}

fn creator(s: &State, p: &Palette) -> El {
    row()
        .gap(24.0)
        .items_end()
        .child(controls::labelled(
            p,
            "Type text",
            row()
                .gap(8.0)
                .child(controls::field(
                    p,
                    "macro-text",
                    "Text to type",
                    &s.ui.macro_text,
                    320.0,
                    |s: &mut State| &mut s.ui.macro_text,
                    State::add_text,
                ))
                .child(controls::outline(
                    p,
                    "macro-text-add",
                    "Add text",
                    true,
                    State::add_text,
                )),
        ))
        .child(controls::labelled(
            p,
            "Wait, in ms",
            row()
                .gap(8.0)
                .child(controls::field(
                    p,
                    "macro-delay",
                    "Delay",
                    &s.ui.macro_delay,
                    90.0,
                    |s: &mut State| &mut s.ui.macro_delay,
                    State::add_delay,
                ))
                .child(controls::outline(
                    p,
                    "macro-delay-add",
                    "Add delay",
                    true,
                    State::add_delay,
                )),
        ))
}

pub fn view(s: &State, p: &Palette) -> El {
    let Some(kb) = s.ready() else { return el() };
    let content = match kb.macros.get(s.ui.macro_index) {
        None => surface::empty(
            p,
            "No macros yet",
            "Press New to create one, then assign it to a key in the Layout Editor.",
        ),
        Some(program) => col()
            .key("editor")
            .gap(16.0)
            .child(surface::card(
                p,
                &format!("Macro {} timeline", s.ui.macro_index + 1),
                timeline(s, p, program),
            ))
            .child(surface::card(p, "Add steps", creator(s, p)))
            .child(surface::heading(p, "Or pick a key to add as a tap"))
            .child(picker::picker(s, p, Some(kc::NO_KEY), true)),
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(24.0)
        .child(header(s, p, tools(s, p, kb)))
        .child(body(p, content))
}
