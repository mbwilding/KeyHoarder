//! The actions of the selected key: what it does on a tap and, for a multi-action key, on a
//! hold, a tap then hold, a double tap and a double tap then hold.

use crate::app::State;
use crate::model::{
    keycode::{self as kc, Action},
    multi_actions::ACTION_NAMES,
};
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

pub const HEIGHT: f32 = 76.0;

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

/// One card per action. `slots` holds a key code per action with 0 for none; `shared` is how
/// many other keys use the same actions.
pub fn strip(
    p: &Palette,
    slots: Option<[u16; 5]>,
    chosen: Option<usize>,
    shared: usize,
    multi_actions: bool,
) -> El {
    let narrow = crate::ui::narrow();
    let mut cards = row().key("actions").w_full().h(HEIGHT).gap(4.0);
    if narrow {
        cards = cards.scroll_x();
    }
    let count = if multi_actions { 5 } else { 1 };
    for i in 0..count {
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
        let mut card = col()
            .key(format!("action/{i}"))
            .role("button")
            .label(ACTION_NAMES[i])
            .help(HINTS[i])
            .focusable(slots.is_some())
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(if narrow { 150.0 } else { 0.0 })
            .h_full()
            .px(14.0)
            .py(10.0)
            .gap(8.0)
            .radius(theme::RADIUS)
            .fill(p.faint.alpha(if on { 0.22 } else { 0.12 }))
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
            card = card
                .hover_fill(p.faint.alpha(0.22))
                .on_press(move |s: &mut State| s.select_slot(i));
        }
        cards = cards.child(if on {
            card.border_gradient(2.0, p.pink, p.violet)
        } else {
            card
        });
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
