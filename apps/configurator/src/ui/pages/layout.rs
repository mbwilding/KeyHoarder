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
        } else {
            s.ui.selected = (s.ui.selected != Some(index)).then_some(index);
            s.ui.slot = 0;
        }
    };
    let Some(layout) = kb.layout else {
        return board(
            p,
            kb,
            layer,
            space,
            |i| selected == Some(i),
            |_| false,
            press,
        );
    };
    let face = |index: usize| Face {
        legend: kb.legend(kb.key(layer, index)),
        selected: selected == Some(index),
        led: kb.led_color(layer, index),
        ..Face::default()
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
    row()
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

pub fn view(s: &State, p: &Palette, space: &Space) -> El {
    let Some(kb) = s.ready() else { return el() };
    let room = (
        space.width,
        space.height - 64.0 - picker::HEIGHT - actions::HEIGHT - 3.0 * 16.0,
    );
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(header(s, p, tools(s, p, kb)))
        .child(
            col()
                .grow(1.0)
                .min_h(0.0)
                .justify_center()
                .child(lit_board(s, p, kb, room)),
        )
        .children((!s.coloring()).then(|| {
            let code = s.ui.selected.map(|i| kb.key(s.ui.layer, i));
            let shared = code.map_or(0, |c| match kc::decode(c) {
                kc::Action::Superkey(_) => kb.uses(c).saturating_sub(1),
                _ => 0,
            });
            actions::strip(p, code.map(|c| kb.slots(c)), s.ui.slot, shared)
        }))
        .child(picker::with_colors(s, p, s.picked(), colors(s, p, kb)))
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
