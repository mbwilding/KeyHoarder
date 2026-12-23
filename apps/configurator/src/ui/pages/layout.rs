//! Layout Editor: a layer selector, the keyboard and the key picker.

use crate::app::{Dialog, Keyboard, State};
use crate::model::keycode as kc;
use crate::ui::components::controls::Scroll;
use crate::ui::components::{
    actions, controls,
    keyboard::{self, ChordBadge, Face},
    picker, select, surface,
};
use crate::ui::theme::Palette;
use crate::ui::{HEADER, MARGIN, Space, TOOLS_INLINE, header};
use rune::{El, col, el, row};

/// Layer chips shared with the chord editor.
pub fn layer_chips(
    p: &Palette,
    kb: &Keyboard,
    selected: u8,
    prefix: &str,
    choose: impl Fn(&mut State, u8) + Clone + 'static,
) -> El {
    let mut chips = row().gap(4.0).items_center().flex_wrap().shrink();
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

fn rename_row(s: &State, p: &Palette, kb: &Keyboard, number: u8) -> El {
    let limit = usize::from(kb.device.layer_name_bytes);
    let field = controls::field(
        p,
        "layer-name",
        &format!("Layer {number}"),
        &s.ui.layer_name,
        0.,
        |s: &mut State| &mut s.ui.layer_name,
        State::rename_layer,
    )
    .max_len(limit)
    .on_input_change(move |s: &mut State, _| {
        let edit = &mut s.ui.layer_name;
        if edit.text.len() > limit {
            let end = edit.focus;
            let mut keep = end;
            while keep > 0 && edit.text.len() - (end - keep) > limit {
                keep = rune::edit::prev_char(&edit.text, keep);
            }
            edit.amend_text(format!("{}{}", &edit.text[..keep], &edit.text[end..]));
        }
    })
    .h(34.)
    .grow(1.)
    .shrink()
    .border(1., p.accent);
    row()
        .h(38.)
        .gap(2.)
        .items_center()
        .pl(14.)
        .child(
            rune::text(format!("#{number}."))
                .font(crate::ui::theme::STRONG)
                .color(p.soft),
        )
        .child(field)
        .child(controls::row_tool(
            p,
            "layer-name-apply",
            "Apply name",
            "Apply name",
            State::rename_layer,
        ))
        .child(controls::row_tool(
            p,
            "layer-name-cancel",
            "Cancel rename",
            "Cancel rename",
            |s| s.ui.renaming = None,
        ))
}

fn tools(s: &State, p: &Palette, kb: &Keyboard, height: f32) -> El {
    let active = s.ui.layer;
    let items = s.ui.menu.then(|| {
        let mut rows = col()
            .key("layer-list")
            .max_h((height - 196.).max(82.))
            .gap(2.);
        for layer in 0..kb.layers() {
            let title = kb.layer_title(layer);
            let number = layer + 1;
            let item = if s.ui.renaming == Some(layer) {
                rename_row(s, p, kb, number)
            } else {
                row()
                    .h(38.)
                    .items_center()
                    .gap(2.)
                    .child(
                        select::option(
                            p,
                            usize::from(layer),
                            format!("layer/{layer}"),
                            title,
                            layer == active,
                            move |s| s.select_layer(layer),
                        )
                        .h(36.),
                    )
                    .child(controls::row_tool(
                        p,
                        format!("layer-rename/{layer}"),
                        "Rename",
                        &format!("Rename layer {number}"),
                        move |s| s.begin_rename(layer),
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("layer-copy/{layer}"),
                        "Copy from",
                        &format!("Copy another layer into layer {number}"),
                        move |s| s.open_dialog(Dialog::CopyLayer, layer),
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("layer-clear/{layer}"),
                        "Clear",
                        &format!("Clear layer {number}"),
                        move |s| s.open_dialog(Dialog::ClearLayer, layer),
                    ))
            };
            rows = rows.child(item.key(format!("layer-row/{layer}")));
        }
        select::menu(p, "layer-select", 350.).child(rows.vertical(p))
    });
    select::selector(
        p,
        "layer-select",
        "Layers",
        (usize::from(active) + 1, &kb.layer_title(active)),
        items,
        vec![],
    )
}

/// A row that becomes a column on a narrow screen.
fn stack() -> El {
    if crate::ui::narrow() { col() } else { row() }
}

fn member_name(kb: &Keyboard, layer: u8, position: u8) -> String {
    let legend = kb.legend(kb.key(layer, position.into()));
    if legend.label.is_empty() {
        format!("Key {position}")
    } else {
        legend.compact()
    }
}

fn chord_badge(
    kb: &Keyboard,
    layer: u8,
    position: usize,
    editing: Option<usize>,
) -> Option<ChordBadge> {
    if !kb.features().chords {
        return None;
    }
    let position = u8::try_from(position).ok()?;
    let mut matches: Vec<_> = kb
        .chords
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            c.layer == layer
                && (Some(*i) == editing || c.enabled && c.complete())
                && c.keys.contains(&position)
        })
        .collect();
    if let Some(active) = matches.iter().position(|(i, _)| Some(*i) == editing) {
        matches[..=active].rotate_right(1);
    }
    let first = matches.first()?.0;
    let label = match matches.as_slice() {
        [_] => format!("#{}", first + 1),
        [_, (second, _)] => format!("#{} #{}", first + 1, second + 1),
        _ => format!("#{} +{}", first + 1, matches.len() - 1),
    };
    let help = matches
        .iter()
        .map(|(i, chord)| {
            let keys = chord
                .keys
                .iter()
                .map(|&k| member_name(kb, layer, k))
                .collect::<Vec<_>>()
                .join(" + ");
            let result = if chord.action == kc::NO_KEY {
                "Not set".into()
            } else {
                kc::action_label(chord.action)
            };
            let status = if !chord.enabled {
                " (disabled)"
            } else if !chord.complete() {
                " (incomplete)"
            } else {
                ""
            };
            format!("Chord #{}{}   {keys} → {result}", i + 1, status)
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(ChordBadge {
        label,
        help,
        editing: Some(first) == editing,
    })
}

#[test]
fn badges_match_the_chord_list_and_show_overlaps_on_their_layer() {
    let mut s = State::new();
    s.connect_demo();
    for other in [18, 19, 20] {
        s.add_chord();
        s.toggle_chord_key(17);
        s.toggle_chord_key(other);
        s.set_chord_action(41);
    }
    let kb = s.ready().unwrap();
    let badge = chord_badge(kb, 0, 17, None).unwrap();
    assert_eq!(badge.label, "#1 +2");
    assert!(badge.help.contains("Q + W → Escape"));
    assert_eq!(badge.help.lines().count(), 3);
    assert_eq!(chord_badge(kb, 0, 18, None).unwrap().label, "#1");
    assert!(chord_badge(kb, 1, 17, None).is_none());
    s.toggle_chord();
    let kb = s.ready().unwrap();
    assert_eq!(chord_badge(kb, 0, 17, None).unwrap().label, "#1 #2");
    assert!(chord_badge(kb, 0, 20, None).is_none());
    let edited = chord_badge(kb, 0, 17, Some(2)).unwrap();
    assert!(edited.editing && edited.label.starts_with("#3"));
    s.add_chord();
    s.toggle_chord_key(21);
    let kb = s.ready().unwrap();
    assert!(chord_badge(kb, 0, 21, None).is_none());
    assert_eq!(chord_badge(kb, 0, 21, Some(3)).unwrap().label, "#4");
}

/// The Layout Editor's keyboard with its underglow. A click selects a key, or paints it while
/// the colors are open, and dragging a key onto another swaps them.
fn lit_board(s: &State, p: &Palette, kb: &Keyboard, unit: f32) -> El {
    let (layer, selected) = (s.ui.layer, s.ui.selected);
    let press = |s: &mut State, index: usize| {
        if s.coloring() {
            s.paint_key(index);
        } else if s.editing_chord() {
            s.toggle_chord_key(index as u8);
        } else {
            s.ui.selected = (s.ui.selected != Some(index)).then_some(index);
            s.ui.slot = 0;
        }
    };
    let editing =
        (!s.ui.expanded && (s.editing_chord() || s.picking_result())).then_some(s.ui.chord);
    let face = |index: usize| {
        let chord = chord_badge(kb, layer, index, editing);
        let mut face = Face {
            legend: kb.legend(kb.key(layer, index)),
            ring: (!s.ui.expanded && selected == Some(index)).then_some(p.selection),
            marked: kb.is_held(index) || chord.as_ref().is_some_and(|b| b.editing),
            chord,
            led: kb.led_color(layer, index),
            ..Face::default()
        };
        if let Some(drag) = &s.ui.key_drag {
            drag.preview_swap(kb, p, layer, index, &mut face);
        }
        face
    };
    let Some(layout) = kb.layout else {
        return keyboard::grid(p, kb.device.rows, kb.device.columns, unit, face, press);
    };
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
    let width = if crate::ui::narrow() {
        (crate::ui::room() - 48.).min(250.)
    } else {
        250.
    };
    let chosen = s.ui.color;
    let mut palette = row().gap(6.0).flex_wrap();
    for entry in 0..kb.palette_len() as u8 {
        palette = palette.child(
            swatch(p, kb.shown(entry), 32.0, entry == chosen)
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
    let kit = p.kit();
    let field_height = if kb.white() { 124. } else { 150. };
    let mut picker = col().gap(8.).child(
        rune_kit::ColorPicker::new(s.ui.hsv)
            .size(width, field_height)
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
                .w(width)
                .child(text("White"))
                .child(el().grow(1.0))
                .child(
                    rune::text(format!("{}", s.ui.white))
                        .font(crate::ui::theme::SMALL)
                        .color(p.soft),
                ),
        );
        picker = picker.child(el().w(width).child(controls::slider(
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
        .gap(20.)
        .px(10.0)
        .child(picker)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.)
                .child(text("Palette"))
                .child(palette)
                .child(text("Paint"))
                .child(fills)
                .child(
                    rune::text(
                        "Pick a colour, then click keys or LEDs to paint them. Editing a palette colour updates every layer that uses it.",
                    )
                    .font(crate::ui::theme::SMALL)
                    .color(p.soft)
                    .wrap(),
                ),
        )
}

/// The chords, shown in place of the key picker: keys pressed together that produce another.
fn chords(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let mut list = col().w_full().max_w(250.0).gap(6.0);
    for (i, chord) in kb.chords.iter().enumerate() {
        let what = if chord.action == 0 {
            "no result".to_owned()
        } else {
            kc::action_label(chord.action)
        };
        list = list.child(controls::chip(
            p,
            format!("chord/{i}"),
            &format!("#{}  layer {}  {what}", i + 1, chord.layer + 1),
            i == s.ui.chord,
            true,
            move |s: &mut State| s.choose_chord(i),
        ));
    }
    list = list.child(
        row()
            .gap(8.0)
            .child(controls::tool(
                p,
                "chord-new",
                "New",
                true,
                State::add_chord,
            ))
            .child(controls::tool(
                p,
                "chord-delete",
                "Delete",
                s.ui.chord < kb.chords.len(),
                State::delete_chord,
            )),
    );
    let Some(chord) = kb.chords.get(s.ui.chord) else {
        return stack().key("chords").gap(28.0).px(10.0).child(list).child(
            rune::text("Press New, click the keys to press together, then pick the result.")
                .font(crate::ui::theme::BODY)
                .color(p.soft)
                .wrap(),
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
    for (i, &position) in chord.keys.iter().enumerate() {
        if i > 0 {
            line = line.child(sign("+"));
        }
        line = line.child(slot(member_name(kb, chord.layer, position), true));
    }
    if chord.keys.is_empty() {
        line = line.child(slot("Click keys above".into(), false));
    }
    line = line.child(sign("=")).child(
        slot(
            if chord.action == 0 {
                "Pick a result".into()
            } else {
                kc::action_label(chord.action)
            },
            chord.action != 0,
        )
        .key("chord-result")
        .role("button")
        .label("Pick the result")
        .focusable(true)
        .hover_brightness(1.2)
        .on_press(State::pick_chord_result),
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
                chord.layer,
                "chord-layer",
                |s: &mut State, layer| {
                    s.set_chord_layer(layer);
                    s.ui.layer = layer;
                },
            ))
            .child(surface::heading(p, "Enabled"))
            .child(controls::switch(
                p,
                "chord-enabled",
                "Enabled",
                chord.enabled,
                State::toggle_chord,
            )),
    );
    if !chord.complete() {
        detail = detail.child(
            rune::text("A chord needs at least two keys and a result.")
                .key("chord-warning")
                .font(crate::ui::theme::SMALL)
                .color(p.warn)
                .wrap(),
        );
    }
    detail = detail.child(
        rune::text(format!("Press the keys marked #{} together. Click a key to add or remove it, or click the result to change it.", s.ui.chord + 1))
            .font(crate::ui::theme::SMALL)
            .color(p.soft)
            .wrap(),
    );
    stack()
        .key("chords")
        .gap(28.0)
        .px(10.0)
        .child(list)
        .child(detail)
}

pub fn view(s: &State, p: &Palette, space: &Space) -> El {
    let Some(kb) = s.ready() else { return el() };
    let (width, height) = kb.layout.map_or_else(
        || (f32::from(kb.device.columns), f32::from(kb.device.rows)),
        |layout| {
            let [_, _, w, h] = keyboard::lit_bounds(layout);
            (w, h)
        },
    );
    if s.ui.expanded {
        let fit = (space.width / width).min(space.height / height);
        let top = if space.width - width * fit < 88. && space.height - height * fit < 88. {
            44.
        } else {
            0.
        };
        let unit = fit.min((space.height - top) / height).max(1.);
        return col()
            .key("expanded-keyboard")
            .grow(1.)
            .center()
            .pt(top)
            .on_escape(|s: &mut State, _| s.toggle_expanded())
            .child(lit_board(s, p, kb, unit).inert())
            .child(
                controls::tool(
                    p,
                    "collapse",
                    "Exit keyboard view",
                    true,
                    State::toggle_expanded,
                )
                .help("Exit keyboard view (Esc)")
                .absolute(space.width - 36., 0.),
            );
    }
    let macros = kb.features().macros && s.ui.macro_open;
    let tools = if macros {
        super::macros::tools(s, p, kb)
    } else {
        tools(s, p, kb, space.height)
    };
    let wide = space.width >= TOOLS_INLINE;
    let mut page = col().grow(1.0).min_h(0.0).gap(16.0);
    if wide {
        page = page.child(header(s, p, tools));
    } else {
        page = page
            .child(header(s, p, el()))
            .child(row().key("tools").min_h(44.0).items_center().child(tools));
    }
    let bar = if wide { 0.0 } else { 44.0 + MARGIN };
    let available = (space.height - HEADER - bar - 2. * MARGIN).max(1.);
    let action_height = if kb.features().multi {
        actions::HEIGHT + MARGIN + if crate::ui::narrow() { 12. } else { 0. }
    } else {
        0.
    };
    let preferred = if macros {
        super::macros::preferred_height()
    } else {
        action_height + picker::COMPACT + if crate::ui::narrow() { 48. } else { 0. }
    };
    let limit = space.width / width * height;
    let minimum = (available * 0.25)
        .min(height * if macros { 12. } else { 16. })
        .min(limit);
    let low = (available - limit).max(48.).min(available - minimum);
    let high = available - minimum;
    let preferred = if !macros && crate::ui::narrow() {
        preferred.min(available * 0.6)
    } else {
        preferred
    };
    let panel_height = preferred.clamp(low, high);
    let unit = ((available - panel_height) / height).max(1.);
    let board = lit_board(s, p, kb, unit);
    let board = if s.picking_result() {
        board.inert()
    } else {
        board
    };
    let old = crate::ui::ROOM.replace((space.width - 2. * controls::GUTTER).max(1.));
    let (width, panel) = if macros {
        (1400., super::macros::panel(s, p, kb))
    } else {
        let panel = lower(
            s,
            p,
            kb,
            (panel_height - action_height).max(picker::COMPACT),
        );
        (
            picker::WIDTH,
            super::scrolling(p, "layout-body", panel).grow(1.),
        )
    };
    crate::ui::ROOM.set(old);
    let lower = col()
        .w(space.width.min(width + 2. * controls::GUTTER))
        .pl(controls::GUTTER)
        .self_center()
        .grow(1.)
        .min_h(0.)
        .pt(MARGIN)
        .child(panel);
    page.child(col().grow(1.).min_h(0.).child(board).child(lower))
}

/// The selected key's actions and the picker.
fn lower(s: &State, p: &Palette, kb: &Keyboard, picker_height: f32) -> El {
    let features = kb.features();
    let mut panel = col().gap(MARGIN);
    if features.multi {
        let code = s.ui.selected.map(|i| kb.key(s.ui.layer, i));
        let shared = code.map_or(0, |c| match kc::decode(c) {
            kc::Action::MultiAction(_) => kb.uses(c).saturating_sub(1),
            _ => 0,
        });
        let chosen = (!s.picking_result()).then_some(s.ui.slot);
        panel = panel.child(actions::strip(p, code.map(|c| kb.slots(c)), chosen, shared));
    }
    panel.child(picker::with_extras(
        s,
        p,
        s.picked(),
        picker::Extras {
            height: picker_height,
            colors: features.lighting.then(|| colors(s, p, kb)),
            chords: features.chords.then(|| chords(s, p, kb)),
        },
    ))
}

/// The open dialog of the layout editor, drawn over the whole window.
pub fn dialog(s: &State, p: &Palette) -> Option<El> {
    let kb = s.ready()?;
    let close: fn(&mut State) = |s| s.ui.dialog = None;
    let cancel = controls::outline(p, "dialog-cancel", "Cancel", true, close);
    let (dialog, target) = s.ui.dialog?;
    let title = kb.layer_title(target);
    let title = format!("#{}  {title}", target + 1);
    Some(match dialog {
        Dialog::CopyLayer => {
            let mut list = col().gap(6.0);
            for layer in (0..kb.layers()).filter(|&l| l != target) {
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
