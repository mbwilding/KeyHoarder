//! Macro Editor: a timeline of steps and the ways to add them.

use crate::app::{Keyboard, MacroAction, State};
use crate::model::{
    keycode as kc,
    macros::{self, Macro, Step},
};
use crate::ui::components::{
    controls,
    picker::{self, Scope},
    select, surface,
};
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
            "This macro has no steps yet. Add some under Configure.",
        ));
    }
    let chosen = s.ui.macro_step.filter(|&i| i < program.len());
    let is_key = chosen.is_some_and(|i| !matches!(program[i], Step::Delay(_) | Step::Other(_)));
    let step = chosen.unwrap_or(0);
    let controls_row = row()
        .gap(8.0)
        .items_center()
        .child(controls::tool(
            p,
            "step-left",
            "Move left",
            chosen.is_some_and(|i| i > 0),
            move |s: &mut State| s.move_step(step, false),
        ))
        .child(controls::tool(
            p,
            "step-right",
            "Move right",
            chosen.is_some_and(|i| i + 1 < program.len()),
            move |s: &mut State| s.move_step(step, true),
        ))
        .child(controls::tool(
            p,
            "step-cycle",
            "Tap / press / release",
            is_key,
            move |s: &mut State| s.cycle_step(step),
        ))
        .child(controls::tool(
            p,
            "step-delete",
            "Delete step",
            chosen.is_some(),
            move |s: &mut State| s.delete_step(step),
        ));
    let hint = if chosen.is_some() {
        "New steps go after the selected step."
    } else {
        "New steps go at the end. Select a step to move, change or delete it."
    };
    col()
        .w_full()
        .gap(12.0)
        .child(steps)
        .child(controls_row)
        .child(text(hint).font(theme::SMALL).color(p.muted))
}

fn icon(p: &Palette, action: MacroAction, on: bool) -> El {
    let path = match action {
        MacroAction::Text => "M6 17 12 4l6 13M8.3 12h7.4M5 21h14",
        MacroAction::Keys => "M3 6h18v12H3zM6.5 10h1M10 10h1M13.5 10h1M17 10h.5M7 14h10",
        MacroAction::Special => {
            "M5 21 15 9M14 3l1.2 3.3L18.5 7.5 15.2 8.7 14 12l-1.2-3.3L9.5 7.5l3.3-1.2zM19 14v4M17 16h4"
        }
        MacroAction::Delay => "M12 21a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM12 9v4M10 2h4",
    };
    el().size(24.0, 24.0).shape(
        rune::Shape::new()
            .stroke_svg(
                path,
                1.5,
                rune::LineCap::Round,
                if on { p.text } else { p.soft },
            )
            .view_box(24.0, 24.0),
    )
}

fn actions(s: &State, p: &Palette) -> El {
    let mut list = col().w(240.0).padding(20.0).gap(4.0).child(
        el().pb(14.0)
            .child(text("Actions").font(theme::BIG).color(p.text)),
    );
    for (action, title) in [
        (MacroAction::Text, "Text"),
        (MacroAction::Keys, "Keys"),
        (MacroAction::Special, "Special functions"),
        (MacroAction::Delay, "Delay"),
    ] {
        let on = s.ui.macro_action == action;
        list = list.child(
            row()
                .key(format!("macro-action/{action:?}"))
                .role("tab")
                .label(title)
                .focusable(true)
                .w_full()
                .h(44.0)
                .pl(10.0)
                .gap(10.0)
                .items_center()
                .radius(4.0)
                .fill(if on { p.well } else { p.well.alpha(0.0) })
                .hover_fill(p.well)
                .on_press(move |s: &mut State| s.ui.macro_action = action)
                .child(icon(p, action, on))
                .child(
                    text(title)
                        .font(theme::STRONG)
                        .color(if on { p.text } else { p.soft }),
                )
                .child(el().grow(1.0))
                .child(el().w(3.0).h(24.0).radius(2.0).gradient(
                    if on { p.pink } else { p.pink.alpha(0.0) },
                    if on { p.violet } else { p.violet.alpha(0.0) },
                )),
        );
    }
    list
}

fn configure(s: &State, p: &Palette) -> El {
    let add = |key: &str, run: fn(&mut State)| {
        row()
            .w_full()
            .justify_end()
            .child(controls::primary(p, key, "Add to timeline", true, run))
    };
    let (hint, pane) = match s.ui.macro_action {
        MacroAction::Text => (
            "Type text and the macro gets every key press needed to write it.",
            col()
                .gap(14.0)
                .child(text("Text").font(theme::HEADING).color(p.soft))
                .child(controls::field(
                    p,
                    "macro-text",
                    "Enter text",
                    &s.ui.macro_text,
                    520.0,
                    |s: &mut State| &mut s.ui.macro_text,
                    State::add_text,
                ))
                .child(add("macro-text-add", State::add_text)),
        ),
        MacroAction::Delay => (
            "A delay makes the macro wait before its next step.",
            col()
                .gap(14.0)
                .child(text("Delay, in ms").font(theme::HEADING).color(p.soft))
                .child(controls::field(
                    p,
                    "macro-delay",
                    "Delay",
                    &s.ui.macro_delay,
                    160.0,
                    |s: &mut State| &mut s.ui.macro_delay,
                    State::add_delay,
                ))
                .child(add("macro-delay-add", State::add_delay)),
        ),
        MacroAction::Keys => (
            "Pick a key to add it as a tap. Select the step above to make it a press or a release.",
            picker::scoped(s, p, Some(kc::NO_KEY), true, Scope::Keys),
        ),
        MacroAction::Special => (
            "Layer changes, other macros, media, lighting and mouse actions can be steps too.",
            picker::scoped(s, p, Some(kc::NO_KEY), true, Scope::Special),
        ),
    };
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .padding(20.0)
        .gap(14.0)
        .child(text("Configure").font(theme::BIG).color(p.text))
        .child(surface::callout(p, hint))
        .child(pane.key(format!("configure/{:?}", s.ui.macro_action)))
}

fn editor(s: &State, p: &Palette, program: &Macro) -> El {
    let side = col()
        .w(240.0)
        .padding(20.0)
        .gap(10.0)
        .child(text("Timeline editor").font(theme::TITLE).color(p.text))
        .child(controls::tool(
            p,
            "macro-clear",
            "Clear macro",
            !program.is_empty(),
            State::clear_macro,
        ))
        .child(controls::tool(
            p,
            "macro-play",
            "Run on keyboard",
            !program.is_empty(),
            State::play_macro,
        ));
    col()
        .key("editor")
        .w_full()
        .radius(theme::CARD_RADIUS)
        .fill(p.card)
        .child(
            row().w_full().child(side).child(
                col()
                    .grow(1.0)
                    .flex_basis(0.0)
                    .min_w(0.0)
                    .padding(8.0)
                    .child(timeline(s, p, program)),
            ),
        )
        .child(el().w_full().h(1.0).fill(p.line))
        .child(
            row()
                .w_full()
                .fill(p.raised.alpha(0.35))
                .child(actions(s, p))
                .child(configure(s, p)),
        )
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
            .gap(16.0)
            .child(surface::callout(
                p,
                "A macro is a sequence of key presses, releases and delays that one key plays back.",
            ))
            .child(editor(s, p, program)),
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(24.0)
        .child(header(s, p, tools(s, p, kb)))
        .child(body(p, content))
}
