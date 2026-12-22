//! Shared macros for the active keyboard.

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
use rune::{El, col, el, row, text};

const TIMELINE: f32 = 78.;

pub fn preferred_height() -> f32 {
    let base = TIMELINE + 16. + 1. + 240.;
    if crate::ui::narrow() {
        base + 52. + 48.
    } else {
        base
    }
}

fn step_text(step: &Step) -> (&'static str, String) {
    let key = |code: u16| kc::describe(code).compact();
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

/// The header tools while a macro is edited.
pub fn tools(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let any = s.ui.macro_index < kb.macros.len();
    select::boxed(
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
        vec![
            controls::tool(p, "macro-new", "New", true, State::add_macro),
            controls::tool(p, "macro-clone", "Clone", any, State::clone_macro),
            controls::tool(p, "macro-delete", "Delete", any, State::delete_macro),
            controls::tool(
                p,
                "macro-back",
                "Back to keyboard",
                true,
                State::close_macros,
            ),
        ],
    )
}

/// A small icon button on a timeline tile.
fn tile_tool(
    key: String,
    label: &str,
    path: &'static str,
    ink: rune::Color,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let b = el()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(enabled)
        .disabled(!enabled)
        .size(20.0, 20.0)
        .center()
        .radius(3.0)
        .child(
            el().size(16.0, 16.0).shape(
                rune::Shape::new()
                    .stroke_svg(
                        path,
                        1.4,
                        rune::LineCap::Round,
                        ink.alpha(if enabled { 0.9 } else { 0.3 }),
                    )
                    .view_box(24.0, 24.0),
            ),
        );
    if enabled {
        b.hover_fill(ink.alpha(0.18)).on_press(action)
    } else {
        b
    }
}

/// An arrow at one end of the timeline, which moves the selected step.
fn mover(p: &Palette, key: &str, label: &str, path: &'static str, to: Option<(usize, bool)>) -> El {
    let b = el()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(to.is_some())
        .disabled(to.is_none())
        .w(if crate::ui::narrow() { 26. } else { 48. })
        .h(TIMELINE)
        .center()
        .radius(theme::RADIUS)
        .fill(p.raised)
        .child(
            el().size(24.0, 24.0).shape(
                rune::Shape::new()
                    .stroke_svg(
                        path,
                        1.6,
                        rune::LineCap::Round,
                        if to.is_some() { p.text } else { p.faint },
                    )
                    .view_box(24.0, 24.0),
            ),
        );
    match to {
        Some((step, right)) => b
            .hover_brightness(1.2)
            .on_press(move |s: &mut State| s.move_step(step, right)),
        None => b,
    }
}

fn timeline(s: &State, p: &Palette, program: &Macro) -> El {
    let mut steps = row()
        .key("timeline")
        .gap(4.0)
        .scroll_x()
        .scroll_x_wheel(true)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .padding(8.0)
        .h(TIMELINE)
        .radius(theme::RADIUS)
        .fill(p.page);
    for (i, step) in program.iter().enumerate() {
        let (kind, what) = step_text(step);
        let chosen = s.ui.macro_step == Some(i);
        let held = matches!(kind, "PRESS" | "RELEASE");
        let is_key = !matches!(step, Step::Delay(_) | Step::Other(_));
        let ink = if held { p.sidebar } else { p.text };
        let tools = row()
            .w_full()
            .items_center()
            .gap(2.0)
            .child(
                el().size(16.0, 16.0).shape(
                    rune::Shape::new()
                        .stroke_svg(
                            "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
                            2.4,
                            rune::LineCap::Round,
                            ink.alpha(0.45),
                        )
                        .view_box(24.0, 24.0),
                ),
            )
            .child(el().grow(1.0))
            .child(tile_tool(
                format!("step-delete/{i}"),
                "Delete step",
                "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13",
                ink,
                true,
                move |s: &mut State| s.delete_step(i),
            ))
            .child(tile_tool(
                format!("step-cycle/{i}"),
                "Tap, press or release",
                "M5 12h.01M12 12h.01M19 12h.01",
                ink,
                is_key,
                move |s: &mut State| s.cycle_step(i),
            ));
        let label = row()
            .w_full()
            .gap(6.0)
            .items_center()
            .justify_between()
            .child(text(what.clone()).font(theme::STRONG).color(ink))
            .child(text(kind).font(theme::TINY).color(ink.alpha(0.7)));
        let tile = col()
            .key(format!("step/{i}"))
            .role("button")
            .label(format!("Step {}: {kind} {what}", i + 1))
            .focusable(true)
            .min_w(104.0)
            .h(62.0)
            .px(8.0)
            .py(5.0)
            .justify_between()
            .radius(4.0)
            .fill(if held { p.warn } else { p.gray })
            .border(2.0, if chosen { p.text } else { p.gray.alpha(0.0) })
            .on_press(move |s: &mut State| {
                s.ui.macro_step = if s.ui.macro_step == Some(i) {
                    None
                } else {
                    Some(i)
                };
            });
        steps = steps.child(tile.child(tools).child(label));
    }
    if program.is_empty() {
        steps = steps.child(surface::note(
            p,
            "Choose an action below to add the first step.",
        ));
    }
    let chosen = s.ui.macro_step.filter(|&i| i < program.len());
    row()
        .w_full()
        .gap(4.0)
        .child(mover(
            p,
            "step-left",
            "Move the selected step left",
            "M15 5 8 12l7 7",
            chosen.filter(|&i| i > 0).map(|i| (i, false)),
        ))
        .child(steps)
        .child(mover(
            p,
            "step-right",
            "Move the selected step right",
            "M9 5l7 7-7 7",
            chosen.filter(|&i| i + 1 < program.len()).map(|i| (i, true)),
        ))
}

fn icon(p: &Palette, action: MacroAction, on: bool) -> El {
    let path = match action {
        MacroAction::Record => {
            "M12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10zM12 13.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3z"
        }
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

fn sidebar_width() -> f32 {
    let room = crate::ui::room();
    if room < 1200. { 176. } else { 240. }
}

fn actions(s: &State, p: &Palette) -> El {
    let narrow = crate::ui::narrow();
    let mut list = if narrow {
        row().w_full().padding(6.)
    } else {
        col().w(sidebar_width()).padding(12.)
    }
    .gap(4.);
    for (action, title) in [
        (MacroAction::Record, "Record macro"),
        (MacroAction::Text, "Text"),
        (MacroAction::Keys, "Keys"),
        (MacroAction::Special, "Special"),
        (MacroAction::Delay, "Delay"),
    ] {
        let on = s.ui.macro_action == action;
        list = list.child(
            (if narrow {
                row().grow(1.).flex_basis(0.).center().help(title)
            } else {
                row().w_full().pl(10.)
            })
            .key(format!("macro-action/{action:?}"))
            .role("tab")
            .label(title)
            .focusable(true)
            .h(40.0)
            .gap(10.0)
            .items_center()
            .radius(4.0)
            .fill(if on { p.well } else { p.well.alpha(0.0) })
            .hover_fill(p.well)
            .on_press(move |s: &mut State| {
                if action != MacroAction::Record {
                    s.ui.macro_recording = false;
                }
                s.ui.macro_action = action;
            })
            .child(icon(p, action, on))
            .children((!narrow).then(|| {
                text(title)
                    .font(theme::STRONG)
                    .color(if on { p.text } else { p.soft })
            }))
            .children((!narrow).then(|| el().grow(1.0)))
            .children((!narrow).then(|| {
                el().w(3.0).h(24.0).radius(2.0).gradient(
                    if on { p.pink } else { p.pink.alpha(0.0) },
                    if on { p.violet } else { p.violet.alpha(0.0) },
                )
            })),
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
        MacroAction::Record => (
            "Type in this window while recording. Each key is added as a tap with the modifiers held with it; timing and separate presses are not recorded. Escape stops.",
            col()
                .gap(14.0)
                .child(
                    text(if s.ui.macro_recording {
                        "Recording. Press keys now."
                    } else {
                        "Not recording"
                    })
                    .key("record-state")
                    .font(theme::HEADING)
                    .color(if s.ui.macro_recording { p.pink } else { p.soft }),
                )
                .child(
                    row().w_full().justify_end().child(
                        controls::primary(
                            p,
                            "macro-record",
                            if s.ui.macro_recording {
                                "Stop recording"
                            } else {
                                "Start recording"
                            },
                            true,
                            State::toggle_recording,
                        )
                        .chain_on_press(|_: &mut State, tx: &mut rune::Tx| tx.blur()),
                    ),
                ),
        ),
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
                    520f32.min(crate::ui::room() - 24.),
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
            picker::macro_keys(s, p).help(
                "Pick a key to add a tap. Use the step menu to change it to a press or release.",
            ),
        ),
        MacroAction::Special => (
            "Choose an action to add it to the timeline.",
            picker::scoped(s, p, Some(kc::NO_KEY), Scope::Special),
        ),
    };
    (if crate::ui::narrow() {
        col().w_full()
    } else {
        col().grow(1.).shrink()
    })
    .min_w(0.0)
    .padding(12.0)
    .gap(12.0)
    .children(
        (!matches!(s.ui.macro_action, MacroAction::Keys | MacroAction::Special))
            .then(|| surface::callout(p, hint)),
    )
    .child(pane.key(format!("configure/{:?}", s.ui.macro_action)))
}

fn editor(s: &State, p: &Palette, kb: &Keyboard, program: &Macro) -> El {
    let stack = || if crate::ui::narrow() { col() } else { row() };
    let narrow = crate::ui::narrow();
    let side = col()
        .w(if narrow { 116. } else { sidebar_width() })
        .px(if narrow { 4. } else { 12. })
        .py(6.)
        .gap(4.)
        .child(controls::meter(
            p,
            "Memory",
            macros::used(&kb.macros),
            kb.macro_capacity(),
        ))
        .child(
            row()
                .gap(6.)
                .child(
                    controls::tool(
                        p,
                        "macro-clear",
                        "Clear",
                        !program.is_empty(),
                        State::clear_macro,
                    )
                    .help("Clear macro"),
                )
                .child(
                    controls::tool(
                        p,
                        "macro-play",
                        "Run",
                        !program.is_empty(),
                        State::play_macro,
                    )
                    .help("Run on keyboard"),
                ),
        );
    col()
        .key("editor")
        .w_full()
        .radius(theme::CARD_RADIUS)
        .fill(p.card)
        .child(
            row().w_full().items_center().child(side).child(
                col()
                    .grow(1.)
                    .flex_basis(0.)
                    .min_w(0.0)
                    .padding(8.0)
                    .child(timeline(s, p, program)),
            ),
        )
        .child(el().w_full().h(1.0).fill(p.line))
        .child(
            stack()
                .w_full()
                .fill(p.raised.alpha(0.35))
                .child(actions(s, p))
                .child(configure(s, p)),
        )
}

/// The editor scrolls as a whole on small screens.
pub fn panel(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let content = match kb.macros.get(s.ui.macro_index) {
        None => surface::empty(
            p,
            "No macros yet",
            "Press New to create a macro. Assign it to keys from the Macros tab.",
        ),
        Some(program) => editor(s, p, kb, program),
    };
    col()
        .key("macro-panel")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(rune::ScrollSpec::default())
        .child(content)
}
