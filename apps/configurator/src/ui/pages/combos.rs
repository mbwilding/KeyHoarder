//! Combo Editor: keys pressed together that produce another key.

use super::layout::{board, layer_chips};
use crate::app::{ComboFocus, Keyboard, State};
use crate::model::{combos::Combo, keycode as kc};
use crate::ui::components::{controls, picker, select, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{Space, header, pages::body};
use rune::{El, col, el, row, text};

fn tools(s: &State, p: &Palette, kb: &Keyboard) -> El {
    row()
        .gap(10.0)
        .items_center()
        .flex_wrap()
        .shrink()
        .child(select::boxed(
            s,
            p,
            "combo-select",
            "Combos",
            (s.ui.combo < kb.combos.len()).then_some(s.ui.combo),
            kb.combos
                .iter()
                .enumerate()
                .map(|(i, c)| (format!("combo/{i}"), kc::name(c.action), i == s.ui.combo))
                .collect(),
            |s: &mut State, i| s.ui.combo = i,
            vec![controls::tool(
                p,
                "combo-delete",
                "Delete",
                s.ui.combo < kb.combos.len(),
                State::delete_combo,
            )],
        ))
        .child(controls::tool(
            p,
            "combo-new",
            "New",
            true,
            State::add_combo,
        ))
        .child(controls::meter(
            p,
            "Combos",
            kb.combos.len(),
            kb.combo_capacity(),
        ))
}

fn formula(s: &State, p: &Palette, kb: &Keyboard, combo: &Combo) -> El {
    let slot = |label: String, filled: bool| {
        el().px(12.0)
            .py(8.0)
            .radius(theme::RADIUS)
            .fill(if filled { p.raised } else { p.chip })
            .border(1.0, p.line)
            .child(
                text(label)
                    .font(theme::STRONG)
                    .color(if filled { p.text } else { p.faint }),
            )
    };
    let plus = |sign: &str| text(sign.to_string()).font(theme::HEADING).color(p.muted);
    let mut line = row().gap(8.0).items_center().flex_wrap();
    for (i, &position) in combo.keys.iter().enumerate() {
        if i > 0 {
            line = line.child(plus("+"));
        }
        let legend = kb.legend(kb.key(combo.layer, position.into()));
        let label = if legend.label.is_empty() {
            format!("Key {position}")
        } else {
            format!("{}{}", legend.top.replace(" /", "/"), legend.label)
        };
        line = line.child(slot(label, true));
    }
    if combo.keys.is_empty() {
        line = line.child(slot("Click keys below".into(), false));
    }
    let action = if combo.action == 0 {
        "Pick a result".to_string()
    } else {
        kc::name(combo.action)
    };
    line = line.child(plus("=")).child(slot(action, combo.action != 0));
    let focus = |focus: ComboFocus, label: &str| {
        controls::chip(
            p,
            format!("combo-focus/{focus:?}"),
            label,
            s.ui.combo_focus == focus,
            true,
            move |s: &mut State| s.ui.combo_focus = focus,
        )
    };
    let mut card = col()
        .gap(14.0)
        .child(line)
        .child(
            row()
                .gap(16.0)
                .items_center()
                .child(surface::heading(p, "On layer"))
                .child(layer_chips(
                    p,
                    kb,
                    combo.layer,
                    "combo-layer",
                    State::set_combo_layer,
                ))
                .child(el().w(8.0))
                .child(surface::heading(p, "Enabled"))
                .child(controls::switch(
                    p,
                    "combo-enabled",
                    "Enabled",
                    combo.enabled,
                    State::toggle_combo,
                )),
        )
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(surface::heading(p, "Editing"))
                .child(focus(ComboFocus::Keys, "The keys"))
                .child(focus(ComboFocus::Action, "The result")),
        );
    if !combo.complete() {
        card = card.child(
            text("A combo needs at least two keys and a result.")
                .key("combo-warning")
                .font(theme::SMALL)
                .color(p.warn),
        );
    }
    card
}

pub fn view(s: &State, p: &Palette, space: &Space) -> El {
    let Some(kb) = s.ready() else { return el() };
    let content = match kb.combos.get(s.ui.combo) {
        None => surface::empty(
            p,
            "No combos yet",
            "Press New, click the keys to press together, then pick the result.",
        ),
        Some(combo) => {
            let editor = match s.ui.combo_focus {
                ComboFocus::Keys => {
                    let keys = combo.keys.clone();
                    board(
                        p,
                        kb,
                        combo.layer,
                        (space.width, 360.0),
                        |_| false,
                        move |i| keys.iter().any(|&k| usize::from(k) == i),
                        |s: &mut State, index| s.toggle_combo_key(index as u8),
                    )
                }
                ComboFocus::Action => picker::picker(s, p, Some(combo.action), false),
            };
            col()
                .key("editor")
                .gap(16.0)
                .child(surface::card(
                    p,
                    &format!("Combo {}", s.ui.combo + 1),
                    formula(s, p, kb, combo),
                ))
                .child(editor.key(format!("combo-editor/{:?}", s.ui.combo_focus)))
        }
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(header(s, p, tools(s, p, kb)))
        .child(body(p, content))
}
