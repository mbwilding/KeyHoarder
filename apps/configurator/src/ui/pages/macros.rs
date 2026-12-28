//! Shared macros for the active keyboard.

mod drag;

pub use drag::{StepDrag, drag_preview};

use crate::app::{Keyboard, MacroAction, State};
use crate::model::{
    keycode as kc,
    macros::{self, Macro, Step},
};
use crate::ui::components::controls::Scroll;
use crate::ui::components::{
    Icon, controls,
    picker::{self, Scope},
    select, surface,
};
use crate::ui::theme::{self, Palette};
use rune::{Color, El, col, el, row, text};

const TIMELINE: f32 = 86.;
const TILE_HEIGHT: f32 = 62.;
const TILE_WIDTH: f32 = 104.;

pub const PREFERRED_HEIGHT: f32 = TIMELINE + 16. + 1. + 240.;

fn step_text(step: &Step) -> (&'static str, String) {
    let key = |code: u16| kc::describe(code).compact();
    match step {
        Step::Delay(ms) => (tr!("macros.step_wait"), tr!("units.milliseconds", ms = ms)),
        Step::Tap(code) => (tr!("macros.step_tap"), key(*code)),
        Step::Down(code) => (tr!("macros.step_press"), key(*code)),
        Step::Up(code) => (tr!("macros.step_release"), key(*code)),
        Step::Other(_) => (tr!("macros.step_other"), tr!("macros.kept_as_is").into()),
    }
}

fn tap_text(code: u16, shift: bool) -> String {
    if let kc::Action::Key {
        usage,
        mods: 0 | kc::SHIFT,
    } = kc::decode(code)
    {
        let shifted = shift || code & kc::SHIFT != 0;
        if (4..=29).contains(&usage) {
            let mut letter = kc::describe(u16::from(usage)).label;
            if !shifted {
                letter.make_ascii_lowercase();
            }
            return letter;
        }
        if let Some((plain, upper)) = crate::model::text::symbols(usage) {
            return if shifted { upper } else { plain }.into();
        }
    }
    format!("[{}]", kc::describe(code).compact())
}

/// What a macro does, shortened for chips.
pub fn summary(program: &Macro) -> String {
    let mut out = String::new();
    let (mut left_shift, mut right_shift) = (false, false);
    for step in program.iter().take(12) {
        match step {
            Step::Down(225) | Step::Up(225) => left_shift = matches!(step, Step::Down(_)),
            Step::Down(229) | Step::Up(229) => right_shift = matches!(step, Step::Down(_)),
            Step::Tap(code) => out.push_str(&tap_text(*code, left_shift || right_shift)),
            Step::Delay(_) => out.push('…'),
            _ => {}
        }
        if out.chars().count() > 14 {
            break;
        }
    }
    if out.is_empty() {
        tr!("picker.empty").into()
    } else {
        out
    }
}

pub fn tools(s: &State, p: &Palette, kb: &Keyboard, height: f32) -> El {
    let active = s.ui.macro_index;
    let items = s.ui.menu.then(|| {
        let mut rows = Vec::new();
        for (i, program) in kb.macros.iter().enumerate() {
            let number = i + 1;
            rows.push(
                select::menu_row()
                    .child(select::option(
                        p,
                        i,
                        format!("macro/{i}"),
                        summary(program),
                        i == active,
                        move |s| s.select_macro(i),
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("macro-clone/{i}"),
                        tr!("macros.clone"),
                        &tr!("macros.clone_macro_number", number = number),
                        move |s| {
                            s.close_selector();
                            s.clone_macro(i);
                        },
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("macro-delete/{i}"),
                        tr!("layout.delete"),
                        &tr!("macros.delete_macro_number", number = number),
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
            tr!("picker.new_macro"),
            kb.macros.len() < usize::from(kc::MACROS),
            |s| {
                s.close_selector();
                s.add_macro();
            },
        );
        select::menu(p, "macro-select", 360.)
            .gap(8.)
            .child(
                row()
                    .gap(8.)
                    .items_center()
                    .child(new.grow(1.))
                    .child(controls::meter(
                        p,
                        tr!("macros.memory"),
                        macros::used(&kb.macros),
                        kb.macro_capacity(),
                    )),
            )
            .children(
                (!rows.is_empty())
                    .then(|| select::list(p, "macro-list", (height - 268.).clamp(84., 436.), rows)),
            )
    });
    let selected = kb.macros.get(active).map(summary);
    let number = if selected.is_some() { active + 1 } else { 0 };
    select::selector(
        p,
        "macro-select",
        tr!("picker.macros"),
        (number, selected.as_deref().unwrap_or(tr!("overlay.none"))),
        items,
    )
}

fn back(p: &Palette) -> El {
    let label = if picker::compact() {
        tr!("devices.back")
    } else {
        tr!("macros.back_to_keys")
    };
    let arrow = Icon::Back.draw(p.gradient.ink, 18.);
    p.button(
        row().center().gap(6.).radius(theme::RADIUS).child(arrow),
        label,
        true,
        true,
    )
    .key("macro-back")
    .role("button")
    .label(tr!("firmware.back_to_keyboard"))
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
fn mover(
    p: &Palette,
    key: &str,
    label: &str,
    path: &'static str,
    to: Option<(usize, usize)>,
) -> El {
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
        Some((from, to)) => b
            .hover_fill(p.chip_hover)
            .on_press(move |s: &mut State| s.move_step(from, to)),
        None => b,
    }
}

struct StepColours {
    fill: Color,
    border: Color,
    label: Color,
}

fn step_colours(p: &Palette, step: &Step, chosen: bool) -> StepColours {
    let (accent, light) = match step {
        Step::Tap(_) => (p.accent_soft, 0xe2dcff),
        Step::Down(_) => (p.good, 0xbcf5eb),
        Step::Up(_) => (p.bad, 0xffd4e0),
        Step::Delay(_) => (p.warn, 0xffebb9),
        Step::Other(_) => (p.muted, 0xe1e4ef),
    };
    let fill = if p.dark {
        p.raised.mix(accent, if chosen { 0.13 } else { 0.08 })
    } else {
        Color::srgb(light).mix(accent, if chosen { 0.15 } else { 0. })
    };
    StepColours {
        fill,
        border: if chosen {
            accent
        } else {
            accent.alpha(if p.dark { 0.25 } else { 0.45 })
        },
        label: accent.mix(p.text, if chosen { 0.38 } else { 0.24 }),
    }
}

fn grip(ink: Color) -> El {
    el().size(16.0, 16.0).shape(
        rune::Shape::new()
            .stroke_svg(
                "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
                2.4,
                rune::LineCap::Round,
                ink.alpha(0.45),
            )
            .view_box(24.0, 24.0),
    )
}

fn face(p: &Palette, (kind, what): (&str, String), colours: &StepColours, top: El) -> El {
    let label = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .justify_between()
        .child(text(what).font(theme::STRONG).color(p.text))
        .child(text(kind).font(theme::TINY).color(colours.label));
    col()
        .min_w(TILE_WIDTH)
        .h(TILE_HEIGHT)
        .px(8.0)
        .py(5.0)
        .justify_between()
        .radius(4.0)
        .fill(colours.fill)
        .child(top)
        .child(label)
}

fn step_tile(p: &Palette, step: &Step, i: usize, chosen: bool, draggable: bool) -> El {
    let (kind, what) = step_text(step);
    let colours = step_colours(p, step, chosen);
    let is_key = !matches!(step, Step::Delay(_) | Step::Other(_));
    let ink = p.text;
    let tools = row()
        .w_full()
        .items_center()
        .gap(2.0)
        .child(grip(ink))
        .child(el().grow(1.0))
        .child(tile_tool(
            format!("step-delete/{i}"),
            tr!("macros.delete_step"),
            "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13",
            ink,
            true,
            move |s: &mut State| s.delete_step(i),
        ))
        .child(tile_tool(
            format!("step-cycle/{i}"),
            tr!("macros.tap_press_or_release"),
            "M5 12h.01M12 12h.01M19 12h.01",
            ink,
            is_key,
            move |s: &mut State| s.cycle_step(i),
        ));
    let description = tr!(
        "macros.step_number_kind_what",
        number = i + 1,
        kind = kind,
        what = what
    );
    let tile = face(p, (kind, what), &colours, tools)
        .key(format!("step/{i}"))
        .role("button")
        .label(description)
        .focusable(true)
        .border(if chosen { 2. } else { 1.5 }, colours.border)
        .on_press(move |s: &mut State| {
            s.ui.macro_step = if s.ui.macro_step == Some(i) {
                None
            } else {
                Some(i)
            };
        });
    if draggable {
        drag::source(tile, i)
    } else {
        tile
    }
}

fn timeline(s: &State, p: &Palette, program: &Macro) -> El {
    let mut steps = row()
        .key("timeline")
        .scroll_x_wheel(true)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h(TIMELINE)
        .radius(theme::RADIUS)
        .fill(p.page);
    let draggable = program.len() > 1 && !s.ui.macro_recording;
    let preview = drag::Preview::new(s);
    if !program.is_empty() {
        steps = steps.child(drag::edge(0));
    }
    for (i, step) in program.iter().enumerate() {
        let tile = step_tile(p, step, i, s.ui.macro_step == Some(i), draggable);
        steps = steps.child(drag::slot(p, preview.as_ref(), i, tile));
    }
    if let Some(last) = program.len().checked_sub(1) {
        steps = steps.child(drag::edge(last).grow(1.));
    } else {
        steps = steps.padding(8.).child(surface::note(
            p,
            tr!("macros.choose_an_action_below_to_add_the"),
        ));
    }
    let chosen = s.ui.macro_step.filter(|&i| i < program.len());
    row()
        .w_full()
        .gap(4.0)
        .child(mover(
            p,
            "step-left",
            tr!("macros.move_the_selected_step_left"),
            "M15 5 8 12l7 7",
            chosen.filter(|&i| i > 0).map(|i| (i, i - 1)),
        ))
        .child(steps.horizontal(p))
        .child(mover(
            p,
            "step-right",
            tr!("macros.move_the_selected_step_right"),
            "M9 5l7 7-7 7",
            chosen
                .filter(|&i| i + 1 < program.len())
                .map(|i| (i, i + 1)),
        ))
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
        (MacroAction::Record, tr!("macros.record_macro")),
        (MacroAction::Text, tr!("macros.text")),
        (MacroAction::Keys, tr!("picker.keys")),
        (MacroAction::Special, tr!("macros.special")),
        (MacroAction::Delay, tr!("overlay.delay")),
    ] {
        let on = s.ui.macro_action == action;
        let key = format!("macro-action/{action:?}");
        let icon = match action {
            MacroAction::Record => Icon::Record,
            MacroAction::Text => Icon::Text,
            MacroAction::Keys => Icon::Keyboard,
            MacroAction::Special => Icon::Special,
            MacroAction::Delay => Icon::Delay,
        };
        let tab = if narrow {
            let label = if action == MacroAction::Record {
                tr!("macros.record")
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
    let stacked = crate::ui::room() < 440.;
    let group = |input: El, action: El| {
        if stacked {
            col()
                .w_full()
                .gap(8.)
                .child(input.w_full())
                .child(action.w_full())
        } else {
            row()
                .w_full()
                .items_center()
                .gap(10.)
                .child(input)
                .child(action)
        }
    };
    let field = |input: El| {
        input
            .h(p.button_height())
            .py((p.button_height() - 16.) / 2.)
    };
    let add = |key: &str, run: fn(&mut State)| {
        controls::primary(p, key, tr!("macros.add_to_timeline"), true, run)
    };
    let (hint, pane) = match s.ui.macro_action {
        MacroAction::Record => (
            tr!("macros.record_taps_and_modifiers_from_a_keyboard"),
            group(
                text(if s.ui.macro_recording {
                    tr!("macros.recording_press_keys_now")
                } else {
                    tr!("macros.not_recording")
                })
                .key("record-state")
                .font(theme::HEADING)
                .color(if s.ui.macro_recording {
                    p.gradient.start
                } else {
                    p.soft
                }),
                controls::primary(
                    p,
                    "macro-record",
                    if s.ui.macro_recording {
                        tr!("macros.stop_recording")
                    } else {
                        tr!("macros.start_recording")
                    },
                    true,
                    State::toggle_recording,
                )
                .chain_on_press(|_: &mut State, tx: &mut rune::Tx| tx.blur()),
            ),
        ),
        MacroAction::Text => (
            tr!("macros.the_macro_types_this_text_one_key"),
            col()
                .gap(8.)
                .child(text(tr!("macros.text")).font(theme::HEADING).color(p.soft))
                .child(group(
                    field(controls::field(
                        p,
                        "macro-text",
                        tr!("macros.enter_text"),
                        &s.ui.macro_text,
                        0.,
                        |s: &mut State| &mut s.ui.macro_text,
                        State::add_text,
                    ))
                    .grow(1.)
                    .shrink(),
                    add("macro-text-add", State::add_text),
                )),
        ),
        MacroAction::Delay => (
            tr!("macros.pause_before_the_next_step"),
            col()
                .gap(8.)
                .child(
                    text(tr!("macros.delay_ms"))
                        .font(theme::HEADING)
                        .color(p.soft),
                )
                .child(group(
                    field(controls::field(
                        p,
                        "macro-delay",
                        tr!("overlay.delay"),
                        &s.ui.macro_delay,
                        160.0,
                        |s: &mut State| &mut s.ui.macro_delay,
                        State::add_delay,
                    )),
                    add("macro-delay-add", State::add_delay),
                )),
        ),
        MacroAction::Keys => (
            tr!("macros.pick_a_key_to_add_it_as"),
            picker::macro_keys(s, p).help(tr!("macros.pick_a_key_to_add_a_tap")),
        ),
        MacroAction::Special => (
            tr!("macros.choose_an_action_to_add_it_to"),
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
        (if phone { row().grow(1.) } else { row().h(34.) })
            .gap(6.)
            .child(
                controls::outline(
                    p,
                    "macro-clear",
                    tr!("dialogs.clear"),
                    !program.is_empty(),
                    State::clear_macro,
                )
                .px(4.)
                .h(if phone { 38. } else { 34. })
                .grow(1.)
                .help(tr!("macros.clear_macro")),
            )
            .child(
                controls::outline(
                    p,
                    "macro-play",
                    tr!("macros.run"),
                    !program.is_empty(),
                    State::play_macro,
                )
                .px(4.)
                .h(if phone { 38. } else { 34. })
                .grow(1.)
                .help(tr!("macros.run_on_keyboard")),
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
                Icon::Macros,
                tr!("macros.no_macros_yet"),
                tr!("macros.open_macros_and_choose_new_macro_to"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::text::steps;

    #[test]
    fn timeline_labels_are_readable_in_both_themes() {
        for theme in [theme::Theme::Light, theme::Theme::Dark] {
            let p = theme.palette(false);
            for step in [
                Step::Down(225),
                Step::Tap(38),
                Step::Up(225),
                Step::Delay(100),
                Step::Other(vec![9]),
            ] {
                for chosen in [false, true] {
                    let colours = step_colours(&p, &step, chosen);
                    let fill = colours.fill.luminance();
                    for label in [p.text, colours.label] {
                        let ink = label.luminance();
                        let contrast = (ink.max(fill) + 0.05) / (ink.min(fill) + 0.05);
                        assert!(contrast >= 4.5, "{theme:?} {step:?} {chosen} {contrast}");
                    }
                }
            }
        }
    }

    #[test]
    fn macro_preview_shows_typed_text_then_a_named_arrow() {
        let (mut program, _) = steps("()");
        program.push(Step::Tap(80));
        assert_eq!(summary(&program), "()[Left]");
        for (code, direction) in [(79, "Right"), (80, "Left"), (81, "Down"), (82, "Up")] {
            assert_eq!(step_text(&Step::Tap(code)).1, direction);
        }
        assert_eq!(step_text(&Step::Down(20484)).1, "Mouse Left");
        assert_eq!(step_text(&Step::Up(20500)).1, "Scroll Left");
    }

    #[test]
    fn macro_preview_tracks_shift_across_taps_and_releases() {
        assert_eq!(summary(&steps("Hi!1").0), "Hi!1");
        let program = vec![
            Step::Down(229),
            Step::Tap(38),
            Step::Tap(39),
            Step::Up(229),
            Step::Tap(39),
            Step::Tap(38 | kc::SHIFT),
        ];
        assert_eq!(summary(&program), "()0(");
    }
}
