//! Live: the keyboard as it is being used, with the active layer and the held keys.

use crate::app::State;
use crate::ui::components::surface;
use crate::ui::pages::layout;
use crate::ui::theme::{self, Palette};
use crate::ui::{Space, header};
use rune::{El, col, el, row, text};

pub fn view(s: &State, p: &Palette, space: &Space) -> El {
    let Some(kb) = s.ready() else { return el() };
    let layer = kb.active_layer.unwrap_or(0);
    let positions = kb.positions();
    let held: Vec<String> = (0..positions)
        .filter(|&i| kb.is_held(i))
        .map(|i| {
            let legend = kb.legend(kb.key(layer, i));
            [legend.top, legend.label].join(" ").trim().to_owned()
        })
        .collect();
    let status = row()
        .gap(12.0)
        .items_center()
        .child(
            row()
                .key("live-layer")
                .gap(8.0)
                .items_center()
                .child(
                    el().size(34.0, 34.0)
                        .center()
                        .radius(theme::RADIUS)
                        .fill(p.accent)
                        .child(
                            text((u16::from(layer) + 1).to_string())
                                .font(theme::STRONG)
                                .color(rune::Color::WHITE),
                        ),
                )
                .child(
                    text(kb.layer_title(layer))
                        .font(theme::HEADING)
                        .color(p.text),
                ),
        )
        .child(
            text(if held.is_empty() {
                "No keys held".to_owned()
            } else {
                held.join("  ")
            })
            .key("live-held")
            .font(theme::BODY)
            .color(p.muted),
        );
    let room = (space.width, space.height - 64.0 - 120.0);
    let board = layout::board(
        p,
        kb,
        layer,
        room,
        |i| kb.is_held(i),
        |_| false,
        |s: &mut State, index| s.simulate_key(index),
    );
    let hint = if s.simulated() {
        "This is the simulated keyboard, which has no keys to press. Click a key to hold it and again to release it."
    } else {
        "Keys light up as you hold them and the layer follows the keyboard. Nothing here changes a setting."
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(header(s, p, status))
        .child(col().grow(1.0).min_h(0.0).justify_center().child(board))
        .child(surface::note(p, hint))
}
