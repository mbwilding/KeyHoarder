//! Shared macros for the active keyboard.

use crate::app::{Keyboard, MacroAction, State};
use crate::model::{
    keycode as kc,
    macros::{self, Macro, Step},
};
use crate::ui::components::controls::Scroll;
use crate::ui::components::{
    controls,
    picker::{self, Scope},
    select, surface,
};
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

const TIMELINE: f32 = 86.;

pub const PREFERRED_HEIGHT: f32 = TIMELINE + 16. + 1. + 240.;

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

pub fn tools(s: &State, p: &Palette, kb: &Keyboard, height: f32) -> El {
    let active = s.ui.macro_index;
    let items = s.ui.menu.then(|| {
        let mut rows = col()
            .key("macro-list")
            .max_h((height - 260.).clamp(80., 400.))
            .gap(2.);
        for (i, program) in kb.macros.iter().enumerate() {
            let number = i + 1;
            rows = rows.child(
                row()
                    .h(38.)
                    .gap(2.)
                    .items_center()
                    .child(
                        select::option(
                            p,
                            i,
                            format!("macro/{i}"),
                            summary(program),
                            i == active,
                            move |s| s.select_macro(i),
                        )
                        .h(36.),
                    )
                    .child(controls::row_tool(
                        p,
                        format!("macro-clone/{i}"),
                        "Clone",
                        &format!("Clone macro {number}"),
                        move |s| {
                            s.close_selector();
                            s.clone_macro(i);
                        },
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("macro-delete/{i}"),
                        "Delete",
                        &format!("Delete macro {number}"),
                        move |s| {
                            s.close_selector();
                            s.delete_macro(i);
                        },
                    )),
            );
        }
        let new = controls::primary(
            p,
            "macro-new",
            "New macro",
            kb.macros.len() < usize::from(kc::MACROS),
            |s| {
                s.close_selector();
                s.add_macro();
            },
        );
        select::menu(p, "macro-select", 350.)
            .gap(4.)
            .child(
                row()
                    .gap(8.)
                    .items_center()
                    .padding(4.)
                    .child(new.grow(1.))
                    .child(controls::meter(
                        p,
                        "Memory",
                        macros::used(&kb.macros),
                        kb.macro_capacity(),
                    )),
            )
            .children((!kb.macros.is_empty()).then(|| rows.vertical(p)))
    });
    let selected = kb.macros.get(active).map(summary);
    let number = if selected.is_some() { active + 1 } else { 0 };
    select::selector(
        p,
        "macro-select",
        "Macros",
        (number, selected.as_deref().unwrap_or("None")),
        items,
    )
}

fn back(p: &Palette) -> El {
    let label = if picker::compact() {
        "Back"
    } else {
        "Back to keys"
    };
    let arrow = el().size(18., 18.).shape(
        rune::Shape::new()
            .stroke_svg(
                "M20 12H4M11 5l-7 7 7 7",
                2.,
                rune::LineCap::Round,
                p.gradient.ink,
            )
            .view_box(24., 24.),
    );
    p.button(
        row().center().gap(6.).radius(theme::RADIUS).child(arrow),
        label,
        true,
        true,
    )
    .key("macro-back")
    .role("button")
    .label("Back to keyboard")
    .focusable(true)
    .h(38.)
    .on_press(State::close_macros)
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
        .size(
            if picker::compact() { 32. } else { 20. },
            if picker::compact() { 30. } else { 20. },
        )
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
        .w(if picker::compact() { 38. } else { 48. })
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
            .hover_fill(p.chip_hover)
            .on_press(move |s: &mut State| s.move_step(step, right)),
        None => b,
    }
}

fn timeline(s: &State, p: &Palette, program: &Macro) -> El {
    let mut steps = row()
        .key("timeline")
        .gap(4.0)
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
        let accent = match step {
            Step::Tap(_) => p.accent_soft,
            Step::Down(_) => p.good,
            Step::Up(_) => p.bad,
            Step::Delay(_) => p.warn,
            Step::Other(_) => p.muted,
        };
        let is_key = !matches!(step, Step::Delay(_) | Step::Other(_));
        let ink = p.text;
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
            .child(text(kind).font(theme::TINY).color(accent));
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
            .fill(p.raised.mix(accent, if chosen { 0.22 } else { 0.08 }))
            .border(1.5, if chosen { accent } else { accent.alpha(0.25) })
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
        .child(steps.horizontal(p))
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
    if crate::ui::room() < 1200. {
        176.
    } else {
        192.
    }
}

fn actions(s: &State, p: &Palette) -> El {
    let narrow = picker::compact();
    let mut list = if narrow {
        el().w_full().equal_columns(5).padding(4.)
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
        let key = format!("macro-action/{action:?}");
        let icon = icon(p, action, on);
        let tab = if narrow {
            let label = if action == MacroAction::Record {
                "Record"
            } else {
                title
            };
            controls::compact_tab(
                p,
                key,
                title,
                label,
                icon,
                on,
                (crate::ui::room() - 8.) / 5.,
            )
        } else {
            controls::tab(p, key, title, on, icon).w_full().h(40.)
        };
        list = list.child(tab.on_press(move |s: &mut State| {
            if action != MacroAction::Record {
                s.ui.macro_recording = false;
            }
            s.ui.macro_action = action;
        }));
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
            "Record taps and modifiers from a keyboard. Timing and separate presses are skipped. Escape stops recording.",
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
                    .color(if s.ui.macro_recording {
                        p.gradient.start
                    } else {
                        p.soft
                    }),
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
            "The macro types this text one key at a time.",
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
            "Pause before the next step.",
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
    (if picker::compact() {
        col().w_full()
    } else {
        col().grow(1.).shrink()
    })
    .min_w(0.0)
    .padding(if picker::compact() { 6. } else { 12. })
    .gap(12.0)
    .children(
        (!matches!(s.ui.macro_action, MacroAction::Keys | MacroAction::Special)
            && (!picker::compact() || s.ui.macro_action == MacroAction::Record))
            .then(|| surface::callout(p, hint)),
    )
    .child(pane.key(format!("configure/{:?}", s.ui.macro_action)))
}

fn editor(s: &State, p: &Palette, program: &Macro) -> El {
    let stack = || if picker::compact() { col() } else { row() };
    let narrow = picker::compact();
    let phone = crate::ui::room() < 470.;
    let side = (if phone {
        row().w_full().items_center()
    } else {
        col().w(if narrow { 116. } else { sidebar_width() })
    })
    .px(if narrow { 4. } else { 12. })
    .py(6.)
    .gap(4.)
    .child(if phone { back(p).grow(1.) } else { back(p) })
    .child(
        row()
            .grow(1.)
            .gap(6.)
            .child(
                controls::outline(
                    p,
                    "macro-clear",
                    "Clear",
                    !program.is_empty(),
                    State::clear_macro,
                )
                .px(4.)
                .h(if phone { 38. } else { 34. })
                .grow(1.)
                .help("Clear macro"),
            )
            .child(
                controls::outline(
                    p,
                    "macro-play",
                    "Run",
                    !program.is_empty(),
                    State::play_macro,
                )
                .px(4.)
                .h(if phone { 38. } else { 34. })
                .grow(1.)
                .help("Run on keyboard"),
            ),
    );
    col()
        .key("editor")
        .w_full()
        .radius(theme::CARD_RADIUS)
        .fill(p.card)
        .child(
            (if phone { col() } else { row().items_center() })
                .w_full()
                .child(side)
                .child(
                    (if phone {
                        col().w_full().px(4.).pb(4.)
                    } else {
                        col().grow(1.).flex_basis(0.).min_w(0.).padding(8.)
                    })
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
        None => col()
            .padding(12.)
            .gap(12.)
            .items_start()
            .child(back(p))
            .child(surface::empty(
                p,
                "No macros yet",
                "Open Macros and choose New macro to add one.",
            )),
        Some(program) => editor(s, p, program),
    };
    col()
        .key("macro-panel")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(content)
        .vertical(p)
}
