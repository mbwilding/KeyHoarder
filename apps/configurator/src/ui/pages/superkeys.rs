//! Superkeys Editor: five actions on one key.

use crate::app::{Keyboard, State};
use crate::model::{
    keycode as kc,
    superkeys::{ACTION_NAMES, NONE, Superkey},
};
use crate::ui::components::{controls, picker, select, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{header, pages::body};
use rune::{El, col, el, row, text};

const HINTS: [&str; 5] = [
    "Press and release once.",
    "Keep the key down.",
    "Tap, then press again and hold.",
    "Tap twice quickly.",
    "Tap twice and hold the second.",
];

fn tools(s: &State, p: &Palette, kb: &Keyboard) -> El {
    row()
        .gap(10.0)
        .items_center()
        .flex_wrap()
        .shrink()
        .child(select::selector(
            s,
            p,
            "superkey-select",
            "Superkeys",
            (s.ui.superkey < kb.superkeys.len()).then_some(s.ui.superkey),
            kb.superkeys
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    (
                        format!("superkey/{i}"),
                        picker::summary(k.iter().copied()),
                        i == s.ui.superkey,
                    )
                })
                .collect(),
            |s: &mut State, i| s.ui.superkey = i,
        ))
        .child(controls::tool(
            p,
            "superkey-new",
            "New",
            true,
            State::add_superkey,
        ))
        .child(controls::tool(
            p,
            "superkey-delete",
            "Delete",
            s.ui.superkey < kb.superkeys.len(),
            State::delete_superkey,
        ))
        .child(controls::meter(
            p,
            "Superkeys",
            kb.superkeys.len(),
            kb.superkey_capacity(),
        ))
}

fn actions(s: &State, p: &Palette, key: &Superkey) -> El {
    let mut cards = row().gap(12.0).w_full();
    for (i, &code) in key.iter().enumerate() {
        let chosen = s.ui.super_action == i;
        let assigned = code != NONE && code != kc::NO_KEY;
        let what = if assigned {
            kc::name(code)
        } else {
            "Nothing".into()
        };
        cards = cards.child(
            col()
                .key(format!("super-action/{i}"))
                .role("button")
                .label(ACTION_NAMES[i])
                .focusable(true)
                .grow(1.0)
                .flex_basis(0.0)
                .padding(14.0)
                .gap(8.0)
                .radius(theme::RADIUS)
                .fill(if chosen { p.accent.alpha(0.8) } else { p.card })
                .border(2.0, if chosen { p.accent_soft } else { p.card })
                .hover_fill(if chosen {
                    p.accent.alpha(0.8)
                } else {
                    p.raised
                })
                .on_press(move |s: &mut State| s.ui.super_action = i)
                .child(text(ACTION_NAMES[i]).font(theme::HEADING).color(p.text))
                .child(
                    text(HINTS[i])
                        .font(theme::SMALL)
                        .color(if chosen { p.text } else { p.muted })
                        .wrap()
                        .w_full(),
                )
                .child(
                    text(what)
                        .font(theme::STRONG)
                        .color(if assigned { p.text } else { p.faint })
                        .wrap()
                        .w_full(),
                ),
        );
    }
    cards
}

pub fn view(s: &State, p: &Palette) -> El {
    let Some(kb) = s.ready() else { return el() };
    let content = match kb.superkeys.get(s.ui.superkey) {
        None => surface::empty(
            p,
            "No Superkeys yet",
            "Press New to create one, then assign it to a key in the Layout Editor.",
        ),
        Some(key) => col()
            .key("editor")
            .gap(16.0)
            .child(surface::note(
                p,
                "A Superkey does something different for each way it is pressed. Choose an action, then pick what it does. No key clears it.",
            ))
            .child(actions(s, p, key))
            .child(picker::picker(s, p, s.picked().map(|c| if c == NONE { 0 } else { c }), true)),
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(24.0)
        .child(header(s, p, tools(s, p, kb)))
        .child(body(p, content))
}
