use crate::app::{Dialog, Keyboard, State};
use crate::model::keycode as kc;
use crate::ui::components::controls::Scroll;
use crate::ui::components::{Icon, controls, keyboard, select, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{self, pages::preferences};
use rune::{El, col, el, row, text};

fn choice(p: &Palette, base: El, key: &str, label: &str) -> El {
    base.key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .w_full()
        .padding(12.)
        .radius(8.)
        .fill(p.panel)
        .border(1., p.line)
        .hover_fill(p.option_hover(false))
        .hover_border(p.accent_soft)
        .press_fill(p.well)
}

fn clear_options(s: &State, p: &Palette) -> El {
    let option = |key: &str, title: &str, detail: &str, icon: Icon| {
        choice(p, row(), key, title)
            .items_center()
            .gap(12.)
            .child(icon.badge(p, 36.))
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .gap(4.)
                    .child(text(title).font(theme::STRONG).color(p.text).wrap())
                    .child(text(detail).font(theme::BODY).color(p.soft).wrap().w_full()),
            )
            .child(controls::line_icon(p, "M9 6l6 6-6 6", false))
    };
    col()
        .gap(8.)
        .child(
            option(
                "clear/none",
                tr!("keycode.no_key"),
                tr!("dialogs.disable_every_key_on_this_layer"),
                Icon::Disabled,
            )
            .on_press(|s: &mut State| s.clear_layer(kc::NO_KEY)),
        )
        .child(
            option(
                "clear/transparent",
                tr!("keycode.transparent"),
                tr!("dialogs.use_keys_from_lower_layers_when_available"),
                Icon::Layers,
            )
            .on_press(|s: &mut State| s.clear_layer(kc::TRANSPARENT)),
        )
        .children(s.factory_layer().map(|factory| {
            option(
                "clear/factory",
                tr!("dialogs.restore_factory_keys"),
                &tr!(
                    "dialogs.use_the_original_factory_name_layout",
                    factory_name = factory.name
                ),
                Icon::Reset,
            )
            .on_press(State::restore_factory_layer)
        }))
}

fn copy_options(kb: &Keyboard, p: &Palette, target: u8, padding: f32) -> (f32, El) {
    let sources: Vec<_> = (0..kb.layers())
        .filter(|&layer| layer != target && !kb.unused_layer(layer))
        .collect();
    if sources.is_empty() {
        return (
            440.,
            surface::note(p, tr!("dialogs.there_are_no_other_layers_to_copy")),
        );
    }
    let preview = kb.layout.filter(|_| !ui::narrow());
    let columns = if preview.is_none() || sources.len() == 1 {
        1
    } else if ui::room() >= 1160. && (sources.len() == 3 || sources.len() >= 5) {
        3
    } else {
        2
    };
    let gap = 12.;
    let width = ui::room().min(480. * columns as f32 + 2. * padding);
    let card_width = (width - 2. * padding - gap * (columns - 1) as f32) / columns as f32;
    let grid = el().equal_columns(columns).gap(gap);
    let cards = sources.into_iter().map(|layer| {
        let name = kb.layer_title(layer);
        let number = format!("#{}", layer + 1);
        let heading = row()
            .w_full()
            .gap(10.)
            .items_center()
            .child(select::number_badge(p, &number, false))
            .child(
                text(&name)
                    .font(theme::STRONG)
                    .color(p.text)
                    .grow(1.)
                    .shrink()
                    .truncate(),
            )
            .child(Icon::Copy.draw(p.detail, 18.));
        choice(
            p,
            col(),
            &format!("copy-from/{layer}"),
            &tr!(
                "dialogs.copy_keys_from_number_name",
                number = number,
                name = name
            ),
        )
        .gap(12.)
        .child(heading)
        .children(preview.map(|layout| {
            let w = card_width - 48.;
            let board =
                keyboard::thumbnail_with(p, layout, [w, w * 0.46], |index| keyboard::Face {
                    legend: kb.legend(kb.key(layer, index)),
                    led: kb.led_color(layer, index),
                    preview: true,
                    ..Default::default()
                });
            el().key(format!("copy-preview/{layer}"))
                .w_full()
                .center()
                .py(14.)
                .fill(p.well)
                .radius(theme::RADIUS)
                .child(board)
        }))
        .on_press(move |s: &mut State| s.copy_layer(layer))
    });
    (width, grid.children(cards))
}

pub fn dialog(s: &State, p: &Palette, height: f32) -> Option<El> {
    let kb = s.ready()?;
    let dialog = s.ui.dialog?;
    let close: fn(&mut State) = |s| s.ui.dialog = None;
    let cancel = controls::outline(p, "dialog-cancel", tr!("picker.cancel"), true, close);
    let padding = if ui::room() < 480. || height < 450. {
        14.
    } else {
        22.
    };
    let (verb, target, (width, body)) = match dialog {
        Dialog::RestoreDefaults => {
            return Some(preferences::defaults_dialog(s, p, height, cancel, close));
        }
        Dialog::CopyLayer(layer) => (
            tr!("dialogs.copy_keys_to"),
            layer,
            copy_options(kb, p, layer, padding),
        ),
        Dialog::ClearLayer(layer) => (tr!("dialogs.clear"), layer, (460., clear_options(s, p))),
    };
    let mut title = tr!(
        "dialogs.verb_layer_number",
        verb = verb,
        number = target + 1
    );
    if let Some(name) = kb
        .layer_names
        .get(usize::from(target))
        .filter(|n| !n.is_empty())
    {
        title.push_str(&format!(" · {name}"));
    }
    let panel = col()
        .padding(padding)
        .gap(16.)
        .child(
            text(title)
                .font(if ui::narrow() {
                    theme::HEADING
                } else {
                    rune::TextStyle::new(18., 600.)
                })
                .color(p.text)
                .wrap(),
        )
        .child(
            body.key("layer-options")
                .min_h(0.)
                .shrink()
                .vertical(p)
                .mr(-controls::GUTTER),
        )
        .child(
            row()
                .items_center()
                .justify_between()
                .gap(12.)
                .child(
                    text(if kb.features().lighting {
                        tr!("dialogs.colors_stay_the_same")
                    } else {
                        tr!("dialogs.only_key_assignments_change")
                    })
                    .font(theme::BODY)
                    .color(p.muted)
                    .shrink()
                    .wrap(),
                )
                .child(cancel),
        );
    Some(surface::modal(p, [width, height], panel, close))
}
