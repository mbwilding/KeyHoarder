//! Layout Editor: a layer selector, the keyboard and the key picker.

use crate::app::{Dialog, Keyboard, State};
use crate::model::keycode as kc;
use crate::ui::components::{
    actions, controls,
    keyboard::{self, Face},
    picker, select, surface,
};
use crate::ui::theme::Palette;
use crate::ui::{Space, header};
use rune::{El, col, el, row};

/// Layer chips shared with the combo editor.
pub fn layer_chips(
    p: &Palette,
    kb: &Keyboard,
    selected: u8,
    prefix: &str,
    choose: impl Fn(&mut State, u8) + Clone + 'static,
) -> El {
    let mut chips = row().gap(4.0).items_center();
    for layer in 0..kb.layers() {
        let choose = choose.clone();
        chips = chips.child(
            controls::chip(
                p,
                format!("{prefix}/{layer}"),
                &(u16::from(layer) + 1).to_string(),
                layer == selected,
                true,
                move |s: &mut State| choose(s, layer),
            )
            .size(34.0, 34.0)
            .px(0.0)
            .py(0.0)
            .center()
            .help(kb.layer_title(layer)),
        );
    }
    chips
}

fn tools(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let layer = s.ui.layer;
    let live = kb.active_layer == Some(layer);
    row()
        .gap(10.0)
        .items_center()
        .flex_wrap()
        .shrink()
        .child(select::boxed(
            s,
            p,
            "layer-select",
            "Layers",
            Some(usize::from(layer)),
            (0..kb.layers())
                .map(|l| (format!("layer/{l}"), kb.layer_title(l), l == layer))
                .collect(),
            |s: &mut State, i| s.show_layer(i as u8),
            vec![
                controls::tool(p, "layer-rename", "Rename", true, |s: &mut State| {
                    s.open_dialog(Dialog::RenameLayer)
                }),
                controls::tool(p, "layer-copy", "Copy from", true, |s: &mut State| {
                    s.open_dialog(Dialog::CopyLayer)
                }),
                controls::tool(p, "layer-clear", "Clear", true, |s: &mut State| {
                    s.open_dialog(Dialog::ClearLayer)
                }),
            ],
        ))
        .child(
            controls::tool(
                p,
                "layer-show",
                if live { "Live" } else { "Go live" },
                !live,
                move |s: &mut State| s.move_keyboard_to_layer(layer),
            )
            .help("Switch the keyboard to this layer"),
        )
        .children(kb.active_layer.map(|active| {
            row()
                .key("live-layer")
                .gap(6.0)
                .items_center()
                .child(
                    rune::text("Keyboard on")
                        .font(crate::ui::theme::SMALL)
                        .color(p.soft),
                )
                .child(
                    el().size(24.0, 24.0)
                        .center()
                        .radius(crate::ui::theme::RADIUS)
                        .fill(p.accent)
                        .child(
                            rune::text((u16::from(active) + 1).to_string())
                                .font(crate::ui::theme::SMALL)
                                .color(rune::Color::WHITE),
                        ),
                )
        }))
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    rune::text("Follow")
                        .font(crate::ui::theme::SMALL)
                        .color(p.soft),
                )
                .child(
                    controls::switch(p, "follow", "Follow", s.ui.follow, |s: &mut State| {
                        s.ui.follow = !s.ui.follow;
                        let active = s.ready().and_then(|kb| kb.active_layer);
                        if let Some(layer) = active.filter(|_| s.ui.follow) {
                            s.show_layer(layer);
                        }
                    })
                    .help("Show the layer the keyboard is on as it changes"),
                ),
        )
}

/// A row that becomes a column on a narrow screen.
fn stack() -> El {
    if crate::ui::narrow() { col() } else { row() }
}

/// The keyboard with the legends of one layer.
pub fn board(
    p: &Palette,
    kb: &Keyboard,
    layer: u8,
    space: (f32, f32),
    selected: impl Fn(usize) -> bool,
    marked: impl Fn(usize) -> bool,
    press: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let face = |index: usize| Face {
        legend: kb.legend(kb.key(layer, index)),
        selected: selected(index),
        marked: marked(index),
        led: kb.led_color(layer, index),
    };
    match kb.layout {
        Some(layout) => {
            let unit = keyboard::unit(layout, space.0, space.1);
            keyboard::keyboard(p, layout, unit, face, press)
        }
        None => keyboard::grid(p, kb.device.rows, kb.device.columns, face, press),
    }
}

/// The Layout Editor's keyboard with its underglow. A click selects a key, or paints it while
/// the colours are open, and dragging a key onto another swaps them.
fn lit_board(s: &State, p: &Palette, kb: &Keyboard, space: (f32, f32)) -> El {
    let (layer, selected) = (s.ui.layer, s.ui.selected);
    let press = |s: &mut State, index: usize| {
        if s.coloring() {
            s.paint_key(index);
        } else if s.comboing() {
            s.toggle_combo_key(index as u8);
        } else {
            s.ui.combo_focus = crate::app::ComboFocus::Keys;
            s.ui.selected = (s.ui.selected != Some(index)).then_some(index);
            s.ui.slot = 0;
        }
    };
    // The keys of the chosen combo, while combos are edited on its layer.
    let combo = (s.comboing() || s.picking_result())
        .then(|| kb.combos.get(s.ui.combo))
        .flatten()
        .filter(|c| c.layer == layer);
    // Held keys light up as well, whatever layer is shown.
    let marked = |i: usize| {
        kb.is_held(i) || combo.is_some_and(|c| c.keys.iter().any(|&k| usize::from(k) == i))
    };
    let Some(layout) = kb.layout else {
        return board(p, kb, layer, space, |i| selected == Some(i), marked, press);
    };
    let face = |index: usize| Face {
        legend: kb.legend(kb.key(layer, index)),
        selected: selected == Some(index),
        marked: marked(index),
        led: kb.led_color(layer, index),
    };
    let [_, _, width, height] = keyboard::lit_bounds(layout);
    let unit = (space.0 / width).min(space.1 / height).clamp(20.0, 64.0);
    let glow = |led: u16| {
        let [r, g, b] = kb.shown(kb.led_entry(layer, led)?);
        ([r, g, b] != [0; 3]).then(|| rune::Color::srgb_u8(r, g, b))
    };
    keyboard::lit(p, layout, unit, face, press, glow, State::press_led)
}

fn swatch(p: &Palette, [r, g, b]: [u8; 3], size: f32, selected: bool) -> El {
    el().size(size, size)
        .radius(6.0)
        .fill(rune::Color::srgb_u8(r, g, b))
        .border(
            if selected { 2.0 } else { 1.0 },
            if selected { p.text } else { p.line },
        )
}

/// The palette and paint tools shown in place of the key picker.
fn colors(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let chosen = s.ui.color;
    let mut palette = row().gap(8.0).flex_wrap();
    for entry in 0..kb.palette_len() as u8 {
        palette = palette.child(
            swatch(p, kb.shown(entry), 36.0, entry == chosen)
                .key(format!("color/{entry}"))
                .role("button")
                .label(format!("Colour {}", entry + 1))
                .focusable(true)
                .hover_brightness(1.15)
                .on_press(move |s: &mut State| s.choose_color(entry)),
        );
    }
    let mut fills = row().gap(8.0).items_center().flex_wrap().child(
        controls::outline(p, "paint/keys", "All keys", true, State::paint_keys)
            .help("Give every key of this layer the selected colour"),
    );
    for (i, strip) in kb.layout.map_or(&[][..], |l| l.strips).iter().enumerate() {
        let now = kb.led_entry(s.ui.layer, strip.first).unwrap_or(0);
        fills = fills.child(
            row()
                .gap(6.0)
                .items_center()
                .child(swatch(p, kb.shown(now), 18.0, false))
                .child(controls::outline(
                    p,
                    format!("paint/strip/{i}"),
                    strip.name,
                    true,
                    move |s: &mut State| s.paint_strip(i),
                )),
        );
    }
    let text = |label: &str| {
        rune::text(label.to_owned())
            .font(crate::ui::theme::STRONG)
            .color(p.text)
    };
    let kit = rune_kit::Kit::neutral(true);
    let mut picker = col().gap(12.0).child(
        rune_kit::ColorPicker::new(s.ui.hsv)
            .size(250.0, 150.0)
            .on_change(|s: &mut State, hsv, _| s.ui.hsv = hsv)
            .on_commit(|s: &mut State, hsv, _| {
                s.ui.hsv = hsv;
                s.commit_color();
            })
            .hex_field(&s.ui.color_hex, |s: &mut State| &mut s.ui.color_hex)
            .build(&kit)
            .key("color-picker"),
    );
    if kb.white() {
        let white = i32::from(s.ui.white);
        picker = picker.child(
            row()
                .w(250.0)
                .child(text("White"))
                .child(el().grow(1.0))
                .child(
                    rune::text(format!("{}", s.ui.white))
                        .font(crate::ui::theme::SMALL)
                        .color(p.soft),
                ),
        );
        picker = picker.child(el().w(250.0).child(controls::slider(
            p,
            "color-white",
            "White",
            f32::from(s.ui.white) / 255.0,
            |s: &mut State, f| s.set_white((f * 255.0).round() as i32),
            move |s: &mut State, by| s.set_white(white + by * 5),
        )));
    }
    stack()
        .key("colors")
        .gap(28.0)
        .px(10.0)
        .child(picker)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(16.0)
                .child(text("Palette"))
                .child(palette)
                .child(text("Paint"))
                .child(fills)
                .child(
                    rune::text(
                        "Pick a colour, then click keys or underglow LEDs to paint them. Changing a palette colour changes every LED that uses it, on every layer.",
                    )
                    .font(crate::ui::theme::SMALL)
                    .color(p.soft)
                    .wrap(),
                ),
        )
}

/// The combos, shown in place of the key picker: keys pressed together that produce another.
fn combos(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let mut list = col().w(250.0).gap(6.0);
    for (i, combo) in kb.combos.iter().enumerate() {
        let what = if combo.action == 0 {
            "no result".to_owned()
        } else {
            kc::name(combo.action)
        };
        list = list.child(controls::chip(
            p,
            format!("combo/{i}"),
            &format!("#{}  layer {}  {what}", i + 1, combo.layer + 1),
            i == s.ui.combo,
            true,
            move |s: &mut State| s.choose_combo(i),
        ));
    }
    list = list.child(
        row()
            .gap(8.0)
            .child(controls::tool(
                p,
                "combo-new",
                "New",
                true,
                State::add_combo,
            ))
            .child(controls::tool(
                p,
                "combo-delete",
                "Delete",
                s.ui.combo < kb.combos.len(),
                State::delete_combo,
            )),
    );
    let Some(combo) = kb.combos.get(s.ui.combo) else {
        return stack().key("combos").gap(28.0).px(10.0).child(list).child(
            rune::text("Press New, click the keys to press together, then pick the result.")
                .font(crate::ui::theme::BODY)
                .color(p.soft),
        );
    };
    let slot = |label: String, filled: bool| {
        el().px(12.0)
            .py(8.0)
            .radius(crate::ui::theme::RADIUS)
            .fill(if filled { p.raised } else { p.chip })
            .border(1.0, p.line)
            .child(
                rune::text(label)
                    .font(crate::ui::theme::STRONG)
                    .color(if filled { p.text } else { p.faint }),
            )
    };
    let sign = |sign: &str| {
        rune::text(sign.to_owned())
            .font(crate::ui::theme::HEADING)
            .color(p.muted)
    };
    let mut line = row().gap(8.0).items_center().flex_wrap();
    for (i, &position) in combo.keys.iter().enumerate() {
        if i > 0 {
            line = line.child(sign("+"));
        }
        let legend = kb.legend(kb.key(combo.layer, position.into()));
        line = line.child(slot(
            if legend.label.is_empty() {
                format!("Key {position}")
            } else {
                format!("{}{}", legend.top.replace(" /", "/"), legend.label)
            },
            true,
        ));
    }
    if combo.keys.is_empty() {
        line = line.child(slot("Click keys above".into(), false));
    }
    line = line.child(sign("=")).child(
        slot(
            if combo.action == 0 {
                "Pick a result".into()
            } else {
                kc::name(combo.action)
            },
            combo.action != 0,
        )
        .key("combo-result")
        .role("button")
        .label("Pick the result")
        .focusable(true)
        .hover_brightness(1.2)
        .on_press(State::pick_combo_result),
    );
    let mut detail = col().grow(1.0).min_w(0.0).gap(14.0).child(line).child(
        row()
            .gap(16.0)
            .items_center()
            .flex_wrap()
            .child(surface::heading(p, "On layer"))
            .child(layer_chips(
                p,
                kb,
                combo.layer,
                "combo-layer",
                |s: &mut State, layer| {
                    s.set_combo_layer(layer);
                    s.ui.layer = layer;
                },
            ))
            .child(surface::heading(p, "Enabled"))
            .child(controls::switch(
                p,
                "combo-enabled",
                "Enabled",
                combo.enabled,
                State::toggle_combo,
            )),
    );
    if !combo.complete() {
        detail = detail.child(
            rune::text("A combo needs at least two keys and a result.")
                .key("combo-warning")
                .font(crate::ui::theme::SMALL)
                .color(p.warn),
        );
    }
    detail = detail.child(
        rune::text("Click keys above to add or remove them. Click the result to change it.")
            .font(crate::ui::theme::SMALL)
            .color(p.soft)
            .wrap(),
    );
    stack()
        .key("combos")
        .gap(28.0)
        .px(10.0)
        .child(list)
        .child(detail)
}

/// The least height the keyboard is drawn in; a shorter window scrolls instead.
const BOARD: f32 = 300.0;
/// Below this width the page's tools take a row of their own under the header.
const WIDE: f32 = 1340.0;

pub fn view(s: &State, p: &Palette, space: &Space) -> El {
    let Some(kb) = s.ready() else { return el() };
    let tools = if s.ui.macro_open {
        super::macros::tools(s, p, kb)
    } else {
        tools(s, p, kb)
    };
    let wide = space.width >= WIDE;
    let bar = if wide { 0.0 } else { 44.0 + 16.0 };
    let fits = space.height - 64.0 - bar - picker::HEIGHT - actions::HEIGHT - 3.0 * 16.0;
    let board = col()
        .justify_center()
        .child(lit_board(s, p, kb, (space.width, fits.max(BOARD))));
    let panel = if s.ui.macro_open {
        super::macros::panel(s, p, kb, actions::HEIGHT + picker::HEIGHT + 16.0)
    } else {
        lower(s, p, kb)
    };
    let mut page = col().grow(1.0).min_h(0.0).gap(16.0);
    if wide {
        page = page.child(header(s, p, tools));
    } else {
        page = page
            .child(header(s, p, el()))
            .child(row().key("tools").min_h(44.0).items_center().child(tools));
    }
    // A narrow picker wraps and grows, so the page scrolls then as well.
    if fits >= BOARD && space.width >= picker::WIDTH {
        page.child(board.grow(1.0).min_h(0.0)).child(panel)
    } else {
        page.child(super::body(
            p,
            col().gap(16.0).child(board.h(fits.max(BOARD))).child(panel),
        ))
    }
}

/// The selected key's actions and the picker.
fn lower(s: &State, p: &Palette, kb: &Keyboard) -> El {
    col()
        .gap(16.0)
        .child(if s.picking_result() {
            row()
                .key("combo-picking")
                .h(actions::HEIGHT)
                .gap(12.0)
                .items_center()
                .child(surface::callout(
                    p,
                    format!("Pick what combo {} does.", s.ui.combo + 1),
                ))
                .child(controls::outline(
                    p,
                    "combo-pick-cancel",
                    "Cancel",
                    true,
                    State::open_combos,
                ))
        } else if s.coloring() || s.comboing() {
            el().h(actions::HEIGHT)
        } else {
            let code = s.ui.selected.map(|i| kb.key(s.ui.layer, i));
            let shared = code.map_or(0, |c| match kc::decode(c) {
                kc::Action::MultiAction(_) => kb.uses(c).saturating_sub(1),
                _ => 0,
            });
            actions::strip(p, code.map(|c| kb.slots(c)), s.ui.slot, shared)
        })
        .child(picker::with_extras(
            s,
            p,
            s.picked(),
            picker::Extras {
                colors: colors(s, p, kb),
                combos: kb
                    .layout
                    .is_none_or(|l| l.features.combos)
                    .then(|| combos(s, p, kb)),
            },
        ))
}

/// The open dialog of the layout editor, drawn over the whole window.
pub fn dialog(s: &State, p: &Palette) -> Option<El> {
    let kb = s.ready()?;
    let close: fn(&mut State) = |s| s.ui.dialog = None;
    let cancel = controls::outline(p, "dialog-cancel", "Cancel", true, close);
    let title = kb.layer_title(s.ui.layer);
    Some(match s.ui.dialog? {
        Dialog::RenameLayer => surface::dialog(
            p,
            &format!("Rename {title}"),
            col()
                .gap(16.0)
                .child(controls::field(
                    p,
                    "layer-name",
                    "Layer name",
                    &s.ui.layer_name,
                    390.0,
                    |s: &mut State| &mut s.ui.layer_name,
                    State::rename_layer,
                ))
                .child(surface::note(
                    p,
                    format!(
                        "Up to {} bytes, stored on the keyboard.",
                        kb.device.layer_name_bytes
                    ),
                ))
                .child(
                    row()
                        .gap(10.0)
                        .justify_end()
                        .child(cancel)
                        .child(controls::primary(
                            p,
                            "layer-name-apply",
                            "Rename",
                            true,
                            State::rename_layer,
                        )),
                ),
            close,
        ),
        Dialog::CopyLayer => {
            let mut list = col().gap(6.0);
            for layer in (0..kb.layers()).filter(|&l| l != s.ui.layer) {
                list = list.child(controls::chip(
                    p,
                    format!("copy-from/{layer}"),
                    &format!("{}  {}", u16::from(layer) + 1, kb.layer_title(layer)),
                    false,
                    true,
                    move |s: &mut State| s.copy_layer(layer),
                ));
            }
            surface::dialog(
                p,
                &format!("Copy another layer over {title}"),
                col()
                    .gap(16.0)
                    .child(list)
                    .child(row().justify_end().child(cancel)),
                close,
            )
        }
        Dialog::ClearLayer => surface::dialog(
            p,
            &format!("Clear {title}"),
            col()
                .gap(16.0)
                .child(surface::note(p, "Fill every key of this layer with:"))
                .child(
                    row()
                        .gap(10.0)
                        .child(controls::chip(
                            p,
                            "clear/none",
                            "No key",
                            false,
                            true,
                            |s: &mut State| s.clear_layer(kc::NO_KEY),
                        ))
                        .child(controls::chip(
                            p,
                            "clear/transparent",
                            "Transparent",
                            false,
                            true,
                            |s: &mut State| s.clear_layer(kc::TRANSPARENT),
                        ))
                        .children(s.factory_layer().map(|factory| {
                            controls::chip(
                                p,
                                "clear/factory",
                                &format!("Factory {}", factory.name),
                                false,
                                true,
                                |s: &mut State| s.restore_factory_layer(),
                            )
                        })),
                )
                .child(row().justify_end().child(cancel)),
            close,
        ),
    })
}
