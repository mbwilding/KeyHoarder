//! Layout Editor: a layer selector, the keyboard and the key picker.

use crate::app::{Dialog, Keyboard, State};
use crate::model::keycode as kc;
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
    select::boxed(
        s,
        p,
        "layer-select",
        "Layers",
        Some(usize::from(layer)),
        (0..kb.layers())
            .map(|l| (format!("layer/{l}"), kb.layer_title(l), l == layer))
            .collect(),
        |s: &mut State, i| s.select_layer(i as u8),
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
            controls::follow(p, s.ui.follow),
            controls::tool(p, "expand", "Expand keyboard", true, State::toggle_expanded),
        ],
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
        Face {
            legend: kb.legend(kb.key(layer, index)),
            selected: !s.ui.expanded && selected == Some(index),
            marked: kb.is_held(index) || chord.as_ref().is_some_and(|b| b.editing),
            chord,
            led: kb.led_color(layer, index),
        }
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
    let chosen = s.ui.color;
    let mut palette = row().gap(8.0).flex_wrap();
    for entry in 0..kb.palette_len() as u8 {
        palette = palette.child(
            swatch(p, kb.shown(entry), 36.0, entry == chosen)
                .key(format!("color/{entry}"))
                .role("button")
                .label(format!("Color {}", entry + 1))
                .focusable(true)
                .hover_brightness(1.15)
                .on_press(move |s: &mut State| s.choose_color(entry)),
        );
    }
    let mut fills = row().gap(8.0).items_center().flex_wrap().child(
        controls::outline(p, "paint/keys", "All keys", true, State::paint_keys)
            .help("Give every key of this layer the selected color"),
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
                        "Pick a color, then click keys or underglow LEDs to paint them. Changing a palette color changes every LED that uses it, on every layer.",
                    )
                    .font(crate::ui::theme::SMALL)
                    .color(p.soft)
                    .wrap(),
                ),
        )
}

/// The chords, shown in place of the key picker: keys pressed together that produce another.
fn chords(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let mut list = col().w(250.0).gap(6.0);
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
                .color(p.warn),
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

fn divider(p: &Palette, current: f32, low: f32, high: f32) -> El {
    row()
        .key("panel-divider")
        .role("separator")
        .label("Resize editor panel")
        .w_full()
        .h(MARGIN)
        .center()
        .cursor(rune::Cursor::ResizeRow)
        .hover_fill(p.accent.alpha(0.12))
        .radius(6.)
        .help("Drag to resize the panel. Double click to reset.")
        .child(el().size(72., 4.).radius(2.).fill(p.muted))
        .on_drag(
            move |s: &mut State, drag: &mut rune::Drag, _: &mut rune::Tx| {
                use rune::Phase;
                match drag.phase {
                    Phase::Down => {
                        drag.data = current;
                        drag.data_xy[0] = s.manager.panel_height.unwrap_or(0.);
                    }
                    Phase::Move | Phase::Up => {
                        let done = matches!(drag.phase, Phase::Up);
                        let original = (drag.data_xy[0] > 0.).then_some(drag.data_xy[0]);
                        if drag.cancelled || drag.escaped {
                            s.resize_panel(original, false);
                        } else if drag.clicks == 2 && drag.dy.abs() < 4. {
                            if done {
                                s.resize_panel(None, true);
                            }
                        } else if drag.dy.abs() > 0.5 {
                            s.resize_panel(Some((drag.data - drag.dy).clamp(low, high)), done);
                        } else {
                            s.resize_panel(original, done);
                        }
                    }
                }
            },
        )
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
    let tools = if s.ui.macro_open {
        super::macros::tools(s, p, kb)
    } else {
        tools(s, p, kb)
    };
    let wide = space.width >= TOOLS_INLINE;
    let bar = if wide { 0.0 } else { 44.0 + MARGIN };
    let available = (space.height - HEADER - bar - 2. * MARGIN).max(1.);
    let action_height = actions::HEIGHT + MARGIN;
    let preferred = if s.ui.macro_open {
        action_height + picker::HEIGHT
    } else {
        action_height + picker::COMPACT + if crate::ui::narrow() { 48. } else { 0. }
    };
    let limit = space.width / width * height;
    let minimum = (available * 0.25).min(height * 16.).min(limit);
    let low = (available - limit).max(48.).min(available - minimum);
    let high = available - minimum;
    let requested = s
        .manager
        .panel_height
        .unwrap_or_else(|| preferred.min(available * if crate::ui::narrow() { 0.6 } else { 0.69 }));
    let panel_height = requested.clamp(low, high);
    let unit = ((available - panel_height) / height).max(1.);
    let board = lit_board(s, p, kb, unit);
    let board = if s.picking_result() {
        board.inert()
    } else {
        board
    };
    let panel = if s.ui.macro_open {
        super::macros::panel(s, p, kb, panel_height)
    } else {
        lower(
            s,
            p,
            kb,
            (panel_height - action_height).max(picker::COMPACT),
        )
    };
    let width = space.width.min(if s.ui.macro_open {
        1400.
    } else {
        picker::WIDTH
    });
    let lower = col()
        .w(width)
        .self_center()
        .grow(1.)
        .min_h(0.)
        .child(divider(p, panel_height, low, high))
        .child(if s.ui.macro_open {
            panel
        } else {
            super::body(p, panel)
        });
    let mut page = col().grow(1.0).min_h(0.0).gap(16.0);
    if wide {
        page = page.child(header(s, p, tools));
    } else {
        page = page
            .child(header(s, p, el()))
            .child(row().key("tools").min_h(44.0).items_center().child(tools));
    }
    page.child(col().grow(1.).min_h(0.).child(board).child(lower))
}

/// The selected key's actions and the picker.
fn lower(s: &State, p: &Palette, kb: &Keyboard, picker_height: f32) -> El {
    let code = s.ui.selected.map(|i| kb.key(s.ui.layer, i));
    let shared = code.map_or(0, |c| match kc::decode(c) {
        kc::Action::MultiAction(_) => kb.uses(c).saturating_sub(1),
        _ => 0,
    });
    let chosen = (!s.picking_result()).then_some(s.ui.slot);
    let panel = col().gap(MARGIN).child(actions::strip(
        p,
        code.map(|c| kb.slots(c)),
        chosen,
        shared,
        kb.layout.is_none_or(|l| l.features.multi_actions),
    ));
    panel.child(picker::with_extras(
        s,
        p,
        s.picked(),
        picker::Extras {
            height: picker_height,
            colors: kb
                .layout
                .is_none_or(|l| l.features.lighting)
                .then(|| colors(s, p, kb)),
            chords: kb
                .layout
                .is_none_or(|l| l.features.chords)
                .then(|| chords(s, p, kb)),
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
    let limit = usize::from(kb.device.layer_name_bytes);
    Some(match dialog {
        Dialog::RenameLayer => surface::dialog(
            p,
            &format!("Rename {title}"),
            col()
                .gap(16.0)
                .child(
                    controls::field(
                        p,
                        "layer-name",
                        "Layer name",
                        &s.ui.layer_name,
                        390.0,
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
                    }),
                )
                .child(surface::note(
                    p,
                    format!("{} of {limit} bytes", s.ui.layer_name.text.len()),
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
