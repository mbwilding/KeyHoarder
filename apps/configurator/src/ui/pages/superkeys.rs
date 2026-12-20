//! Superkeys Editor: five actions on one key.

use crate::app::{Keyboard, State};
use crate::model::{
    keycode::{self as kc, Action},
    superkeys::{ACTION_NAMES, NONE, Superkey},
};
use crate::ui::components::{controls, picker, select, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{header, pages::body};
use rune::{El, col, el, row, text};

const TITLES: [&str; 5] = ["TAP", "HOLD", "TAP & HOLD", "2TAP", "2TAP & HOLD"];

/// Arrows onto a key: one per tap, with a bar under the key while it is held.
const ICONS: [&str; 5] = [
    "M12 3v9M9 9l3 3 3-3M5 17h14M7 17v3h10v-3",
    "M12 3v9M9 9l3 3 3-3M5 17h14M5 20h14",
    "M12 3v9M9 9l3 3 3-3M5 17h14M7 17v3h10v-3M5 22h14",
    "M12 2v5M9.5 5 12 7.5 14.5 5M9.5 9.5 12 12l2.5-2.5M5 17h14M7 17v3h10v-3",
    "M12 2v5M9.5 5 12 7.5 14.5 5M9.5 9.5 12 12l2.5-2.5M5 17h14M5 20h14",
];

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
        .child(select::boxed(
            s,
            p,
            "superkey-select",
            "Multi-action keys",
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
            vec![controls::tool(
                p,
                "superkey-delete",
                "Delete",
                s.ui.superkey < kb.superkeys.len(),
                State::delete_superkey,
            )],
        ))
        .child(controls::tool(
            p,
            "superkey-new",
            "New",
            true,
            State::add_superkey,
        ))
        .child(controls::meter(
            p,
            "Multi-action keys",
            kb.superkeys.len(),
            kb.superkey_capacity(),
        ))
}

fn actions(s: &State, p: &Palette, key: &Superkey) -> El {
    let mut cards = row().gap(4.0).w_full();
    for (i, &code) in key.iter().enumerate() {
        let chosen = s.ui.super_action == i;
        let assigned = code != NONE && code != kc::NO_KEY;
        let (what, mods) = match kc::decode(code) {
            Action::Key { usage, mods } if assigned && mods != 0 => {
                (kc::name(u16::from(usage)), mods)
            }
            _ => (kc::name(code), 0),
        };
        let mut keycap = col()
            .w(132.0)
            .h(60.0)
            .px(10.0)
            .py(6.0)
            .justify_between()
            .radius(theme::RADIUS)
            .fill(p.accent.alpha(if assigned { 0.45 } else { 0.25 }))
            .border(2.0, p.accent.alpha(0.9));
        if assigned {
            keycap = keycap.child(text(what).font(theme::STRONG).color(p.text));
            let mut pills = row().gap(3.0);
            for (flag, name, _) in kc::MODIFIERS {
                if mods & flag != 0 {
                    pills = pills.child(
                        el().px(6.0)
                            .py(1.0)
                            .radius(8.0)
                            .fill(p.sidebar.alpha(0.45))
                            .child(
                                crate::ui::components::modifier(name, theme::TINY, p.text)
                                    .unwrap_or_else(|| text(name).font(theme::TINY).color(p.text)),
                            ),
                    );
                }
            }
            keycap = keycap.child(pills);
        }
        let card = col()
            .key(format!("super-action/{i}"))
            .role("button")
            .label(ACTION_NAMES[i])
            .help(HINTS[i])
            .focusable(true)
            .grow(1.0)
            .flex_basis(0.0)
            .h(154.0)
            .padding(18.0)
            .gap(18.0)
            .radius(theme::RADIUS)
            .fill(p.faint.alpha(if chosen { 0.22 } else { 0.12 }))
            .hover_fill(p.faint.alpha(0.22))
            .on_press(move |s: &mut State| s.ui.super_action = i)
            .child(
                row()
                    .gap(10.0)
                    .items_center()
                    .child(
                        el().size(20.0, 20.0).shape(
                            rune::Shape::new()
                                .stroke_svg(ICONS[i], 1.4, rune::LineCap::Round, p.soft)
                                .view_box(24.0, 24.0),
                        ),
                    )
                    .child(text(TITLES[i]).font(theme::STRONG).color(p.text)),
            )
            .child(keycap);
        cards = cards.child(if chosen {
            card.border_gradient(2.0, p.pink, p.violet)
        } else {
            card
        });
    }
    cards
}

pub fn view(s: &State, p: &Palette) -> El {
    let Some(kb) = s.ready() else { return el() };
    let content = match kb.superkeys.get(s.ui.superkey) {
        None => surface::empty(
            p,
            "No multi-action keys yet",
            "Press New to create one, then assign it to a key in the Layout Editor.",
        ),
        Some(key) => col()
            .key("editor")
            .gap(16.0)
            .child(surface::callout(
                p,
                "A multi-action key does something different for each way it is pressed. Choose an action, then pick what it does. No key clears it.",
            ))
            .child(actions(s, p, key))
            .child(picker::picker(s, p, s.picked().map(|c| if c == NONE { 0 } else { c }), true)),
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(header(s, p, tools(s, p, kb)))
        .child(body(p, content))
}
