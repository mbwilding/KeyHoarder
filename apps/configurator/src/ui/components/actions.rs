//! The actions of the selected key: what it does on a tap and, for a multi-action key, on a
//! hold, a tap then hold, a double tap and a double tap then hold.

use crate::app::State;
use crate::model::{
    keycode::{self as kc, Action},
    multi_actions::ACTION_NAMES,
};

use crate::ui::theme::{self, Palette};
use rune::{El, el, row, text};

pub const HEIGHT: f32 = 62.0;
pub const COMPACT_HEIGHT: f32 = 52.;

const TITLES: [&str; 5] = [
    "Tap",
    "Hold",
    "Tap then hold",
    "Double tap",
    "Double tap hold",
];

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

/// One card per action. `slots` holds a key code per action with 0 for none; `shared` is how
/// many other keys use the same actions.
pub fn strip(p: &Palette, slots: Option<[u16; 5]>, chosen: Option<usize>, shared: usize) -> El {
    let narrow = super::picker::compact();
    if narrow {
        let mut cards = el().key("actions").w_full().equal_columns(5).gap(4.);
        let short = ["Tap", "Hold", "Tap hold", "2 taps", "2x hold"];
        for (i, title) in short.into_iter().enumerate() {
            let code = slots.map_or(kc::NO_KEY, |s| s[i]);
            let active = slots.is_some() && chosen == Some(i);
            let value = if code == kc::NO_KEY {
                if i == 0 {
                    "No key".into()
                } else {
                    "Unset".into()
                }
            } else {
                kc::describe(code).compact()
            };
            let mut card = p
                .action_card(active, slots.is_some())
                .key(format!("action/{i}"))
                .role("button")
                .label(format!("{} · {}", TITLES[i], kc::action_label(code)))
                .help(format!("{} {}", HINTS[i], kc::action_label(code)))
                .focusable(slots.is_some())
                .h(COMPACT_HEIGHT)
                .min_w(0.)
                .px(3.)
                .gap(4.)
                .justify_center()
                .radius(theme::RADIUS)
                .child(
                    text(if crate::ui::room() >= 590. {
                        TITLES[i]
                    } else {
                        title
                    })
                    .font(if crate::ui::room() < 360. {
                        theme::TINY
                    } else {
                        theme::SMALL
                    })
                    .color(if active { p.text } else { p.soft })
                    .align(rune::Align::Center),
                )
                .child(if code == hid_reports::names::BLUETOOTH_PAIRING {
                    row().justify_center().child(super::controls::line_icon(
                        p,
                        super::BLUETOOTH_ICON,
                        false,
                    ))
                } else {
                    text(value)
                        .font(theme::SMALL)
                        .color(if code == kc::NO_KEY { p.muted } else { p.text })
                        .truncate()
                        .align(rune::Align::Center)
                });
            if slots.is_some() {
                card = card.on_press(move |s: &mut State| s.select_slot(i));
            }
            cards = cards.child(card);
        }
        if shared > 0 {
            return rune::col().gap(4.).child(cards).child(
                text(format!(
                    "Shared with {shared} other key{}",
                    if shared == 1 { "" } else { "s" }
                ))
                .key("actions-shared")
                .font(theme::SMALL)
                .color(p.muted),
            );
        }
        return cards;
    }
    let mut cards = row().key("actions").w_full().h(HEIGHT).gap(4.0);

    for i in 0..TITLES.len() {
        let code = slots.map_or(kc::NO_KEY, |s| s[i]);
        let on = slots.is_some() && chosen == Some(i);
        let (what, mods) = match kc::decode(code) {
            Action::None => (String::new(), 0),
            Action::Key { usage, mods }
                if mods != 0 && kc::modified_label(usage, mods).is_none() =>
            {
                (kc::action_label(u16::from(usage)), mods)
            }
            _ => (kc::action_label(code), 0),
        };
        let mut value = row().gap(6.0).items_center().child(if what.is_empty() {
            text(if i == 0 { "No key" } else { "Not set" })
                .font(theme::BODY)
                .color(p.faint)
        } else if code == hid_reports::names::BLUETOOTH_PAIRING {
            super::controls::line_icon(p, super::BLUETOOTH_ICON, false)
        } else {
            text(what).font(theme::STRONG).color(p.text)
        });
        for (flag, name, short) in kc::modifiers() {
            if mods & flag != 0 {
                let name = if flag == kc::RIGHT_ALT { short } else { name };
                value = value.child(
                    el().px(6.0)
                        .py(1.0)
                        .radius(8.0)
                        .fill(p.sidebar.alpha(0.45))
                        .child(
                            super::modifier(name, theme::TINY, p.text)
                                .unwrap_or_else(|| text(name).font(theme::TINY).color(p.text)),
                        ),
                );
            }
        }
        let mut card = p
            .action_card(on, slots.is_some())
            .key(format!("action/{i}"))
            .role("button")
            .label(format!("{} · {}", ACTION_NAMES[i], kc::action_label(code)))
            .help(format!("{} {}", HINTS[i], kc::action_label(code)))
            .focusable(slots.is_some())
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.)
            .h_full()
            .px(14.0)
            .py(7.0)
            .gap(5.0)
            .radius(theme::RADIUS)
            .child(
                row()
                    .gap(8.0)
                    .items_center()
                    .child(
                        el().size(18.0, 18.0).shape(
                            rune::Shape::new()
                                .stroke_svg(ICONS[i], 1.4, rune::LineCap::Round, p.soft)
                                .view_box(24.0, 24.0),
                        ),
                    )
                    .child(text(TITLES[i]).font(theme::SMALL).color(p.soft)),
            )
            .child(value);
        if slots.is_some() {
            card = card.on_press(move |s: &mut State| s.select_slot(i));
        }
        cards = cards.child(card);
    }
    if shared > 0 {
        cards = cards.child(
            el().key("actions-shared").w(120.0).h_full().center().child(
                text(format!(
                    "Shared with {shared} other key{}",
                    if shared == 1 { "" } else { "s" }
                ))
                .font(theme::SMALL)
                .color(p.soft)
                .wrap(),
            ),
        );
    }
    cards
}
