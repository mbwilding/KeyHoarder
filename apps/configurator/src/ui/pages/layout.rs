//! Layout Editor: a layer selector, the keyboard and the key picker.

mod colour;
mod dialogs;
pub use dialogs::dialog;

use crate::app::{Dialog, Keyboard, State};
use crate::model::keycode as kc;
use crate::ui::components::{
    actions, controls,
    keyboard::{self, ChordBadge, Face},
    picker, select, surface,
};
use crate::ui::theme::Palette;
use crate::ui::{self, MARGIN, Space, TOOLS_INLINE, header};
use rune::{El, col, el, row};

/// Layer chips shared with the chord editor.
pub fn layer_chips(
    p: &Palette,
    kb: &Keyboard,
    selected: u8,
    prefix: &str,
    choose: impl Fn(&mut State, u8) + Clone + 'static,
) -> El {
    let mut chips = controls::layer_grid(kb.layers(), 4.);
    for layer in 0..kb.layers() {
        let choose = choose.clone();
        chips = chips.child(
            controls::layer_button(controls::chip(
                p,
                format!("{prefix}/{layer}"),
                &(u16::from(layer) + 1).to_string(),
                layer == selected,
                true,
                move |s: &mut State| choose(s, layer),
            ))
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
        &tr!("layout.layer_number", number = number),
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
    select::menu_row()
        .pl(6.)
        .child(select::number_badge(p, &format!("#{number}"), false))
        .child(field)
        .child(controls::row_tool(
            p,
            "layer-name-apply",
            tr!("layout.apply_name"),
            tr!("layout.apply_name"),
            State::rename_layer,
        ))
        .child(controls::row_tool(
            p,
            "layer-name-cancel",
            tr!("layout.cancel_rename"),
            tr!("layout.cancel_rename"),
            |s| s.ui.renaming = None,
        ))
}

fn tools(s: &State, p: &Palette, kb: &Keyboard, height: f32) -> El {
    let active = s.ui.layer;
    let items = s.ui.menu.then(|| {
        let mut rows = Vec::new();
        let mut hidden = false;
        for layer in 0..kb.layers() {
            if !s.ui.show_unused_layers
                && layer != active
                && s.ui.renaming != Some(layer)
                && kb.unused_layer(layer)
            {
                hidden = true;
                continue;
            }
            let title = kb.layer_title(layer);
            let number = layer + 1;
            let item = if s.ui.renaming == Some(layer) {
                rename_row(s, p, kb, number)
            } else {
                select::menu_row()
                    .child(select::option(
                        p,
                        usize::from(layer),
                        format!("layer/{layer}"),
                        title,
                        layer == active,
                        move |s| s.select_layer(layer),
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("layer-rename/{layer}"),
                        tr!("layout.rename"),
                        &tr!("layout.rename_layer_number", number = number),
                        move |s| s.begin_rename(layer),
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("layer-copy/{layer}"),
                        tr!("layout.copy_from"),
                        &tr!(
                            "layout.copy_another_layer_into_layer_number",
                            number = number
                        ),
                        move |s| s.open_dialog(Dialog::CopyLayer(layer)),
                    ))
                    .child(controls::row_tool(
                        p,
                        format!("layer-clear/{layer}"),
                        tr!("dialogs.clear"),
                        &tr!("layout.clear_layer_number", number = number),
                        move |s| s.open_dialog(Dialog::ClearLayer(layer)),
                    ))
            };
            rows.push(item.key(format!("layer-row/{layer}")));
        }
        if hidden {
            rows.push(
                controls::chip(
                    p,
                    "show-unused-layers",
                    tr!("layout.show_unused_layers"),
                    false,
                    true,
                    |s| s.ui.show_unused_layers = true,
                )
                .h(40.)
                .center(),
            );
        }
        select::menu(p, "layer-select", 360.).child(select::list(
            p,
            "layer-list",
            (height - 204.).max(84.),
            rows,
        ))
    });
    select::selector(
        p,
        "layer-select",
        tr!("picker.layers"),
        (usize::from(active) + 1, &kb.layer_title(active)),
        items,
    )
}

/// A row that becomes a column on a narrow screen.
fn stack() -> El {
    if crate::ui::narrow() { col() } else { row() }
}

fn member_name(kb: &Keyboard, layer: u8, position: u8) -> String {
    let legend = kb.legend(kb.key(layer, position.into()));
    if legend.label.is_empty() {
        tr!("layout.key_position", position = position)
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
                tr!("actions.not_set").into()
            } else {
                kc::action_label(chord.action)
            };
            let status = if !chord.enabled {
                tr!("layout.disabled")
            } else if !chord.complete() {
                tr!("layout.incomplete")
            } else {
                ""
            };
            tr!(
                "layout.chord_number_status_keys_sends_result",
                number = i + 1,
                status = status,
                keys = keys,
                result = result
            )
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
    assert!(badge.help.contains("Q + W sends Escape"));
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

pub(crate) fn key_face(kb: &Keyboard, layer: u8, index: usize, editing: Option<usize>) -> Face {
    let chord = chord_badge(kb, layer, index, editing);
    Face {
        legend: kb.legend(kb.key(layer, index)),
        marked: kb.is_held(index) || chord.as_ref().is_some_and(|b| b.editing),
        chord,
        led: kb.led_color(layer, index),
        ..Face::default()
    }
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
        let mut face = key_face(kb, layer, index, editing);
        face.ring = (!s.ui.expanded && selected == Some(index)).then_some(p.selection);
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

/// The chords, shown in place of the key picker: keys pressed together that produce another.
fn chords(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let mut list = col()
        .w_full()
        .max_w(if ui::narrow() { ui::room() } else { 250. })
        .gap(6.0);
    for (i, chord) in kb.chords.iter().enumerate() {
        let what = if chord.action == 0 {
            tr!("layout.no_result").to_owned()
        } else {
            kc::action_label(chord.action)
        };
        list = list.child(controls::chip(
            p,
            format!("chord/{i}"),
            &tr!(
                "layout.number_layer_layer_what",
                number = i + 1,
                layer = chord.layer + 1,
                what = what
            ),
            i == s.ui.chord,
            true,
            move |s: &mut State| s.choose_chord(i),
        ));
    }
    let can_delete = s.ui.chord < kb.chords.len();
    list = list.child(if ui::narrow() {
        el().w_full()
            .equal_columns(2)
            .gap(8.)
            .child(controls::primary(
                p,
                "chord-new",
                tr!("layout.new_chord"),
                true,
                State::add_chord,
            ))
            .child(controls::danger(
                p,
                "chord-delete".into(),
                tr!("layout.delete"),
                can_delete,
                State::delete_chord,
            ))
    } else {
        row()
            .gap(8.)
            .child(controls::tool(
                p,
                "chord-new",
                tr!("actions.new"),
                true,
                State::add_chord,
            ))
            .child(controls::tool(
                p,
                "chord-delete",
                tr!("layout.delete"),
                can_delete,
                State::delete_chord,
            ))
    });
    let Some(chord) = kb.chords.get(s.ui.chord) else {
        return stack().key("chords").gap(28.0).px(10.0).child(list).child(
            rune::text(tr!("layout.choose_new_select_two_or_more_keys"))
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
        line = line.child(slot(tr!("layout.select_keys").into(), false));
    }
    line = line.child(sign("=")).child(
        slot(
            if chord.action == 0 {
                tr!("layout.pick_a_result").into()
            } else {
                kc::action_label(chord.action)
            },
            chord.action != 0,
        )
        .key("chord-result")
        .role("button")
        .label(tr!("layout.pick_the_result"))
        .focusable(true)
        .hover_brightness(1.2)
        .on_press(State::pick_chord_result),
    );
    let layers = layer_chips(p, kb, chord.layer, "chord-layer", |s, layer| {
        s.set_chord_layer(layer);
        s.ui.layer = layer;
    });
    let enabled = row()
        .gap(8.)
        .items_center()
        .child(surface::heading(p, tr!("layout.enabled")))
        .child(controls::switch(
            p,
            "chord-enabled",
            tr!("layout.enabled"),
            chord.enabled,
            State::toggle_chord,
        ));
    let label = surface::heading(p, tr!("layout.on_layer"));
    let settings = if ui::narrow() {
        col()
            .gap(8.)
            .child(
                row()
                    .items_center()
                    .justify_between()
                    .child(label)
                    .child(enabled),
            )
            .child(layers)
    } else {
        row()
            .gap(16.)
            .items_center()
            .flex_wrap()
            .child(label)
            .child(layers)
            .child(enabled)
    };
    let mut detail = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(14.0)
        .child(line)
        .child(settings);
    if !chord.complete() {
        detail = detail.child(
            rune::text(tr!("layout.a_chord_needs_at_least_two_keys"))
                .key("chord-warning")
                .font(crate::ui::theme::SMALL)
                .color(p.warn)
                .wrap(),
        );
    }
    detail = detail.child(
        rune::text(tr!("layout.chord_help", chord = s.ui.chord + 1))
            .font(crate::ui::theme::SMALL)
            .color(p.soft)
            .wrap(),
    );
    stack()
        .key("chords")
        .gap(if ui::narrow() { 12. } else { 28. })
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
                    tr!("layout.exit_keyboard_view"),
                    true,
                    State::toggle_expanded,
                )
                .help(tr!("layout.exit_keyboard_view_esc"))
                .absolute(space.width - 36., 0.),
            );
    }
    let macros = kb.features().macros && s.ui.macro_open;
    let tools = if macros {
        super::macros::tools(s, p, kb, space.height)
    } else {
        tools(s, p, kb, space.height)
    };
    let touch = space.width < ui::COMPACT_HEADER;
    let split = touch && space.height < 510. && space.width >= 544.;
    let separate = if touch {
        split && space.width < ui::INLINE_HEADER
    } else {
        space.width < TOOLS_INLINE
    };
    let mut tools = Some(tools);
    let (bar, bar_height) = header(
        s,
        p,
        if separate { None } else { tools.take() },
        space.height,
    );
    let gap = if touch { 10. } else { MARGIN };
    let mut page = col().grow(1.).min_h(0.).gap(gap).child(bar);
    let board = |unit: f32| {
        let board = lit_board(s, p, kb, unit.max(1.));
        if s.picking_result() {
            board.inert()
        } else {
            board
        }
    };
    let editor = |width: f32, gestures: bool| {
        let old = ui::ROOM.replace((width - 2. * controls::GUTTER).max(1.));
        let panel = if macros {
            super::macros::panel(s, p, kb)
        } else {
            super::scrolling(p, "layout-body", lower(s, p, kb, gestures)).grow(1.)
        };
        ui::ROOM.set(old);
        col().w(width).pl(controls::GUTTER).min_h(0.).child(panel)
    };
    if split {
        let left = (space.width * 0.45).min(space.width - 312.);
        let gestures = !macros && kb.features().multi && left >= 295.;
        let reserved = if separate { 54. } else { 0. }
            + if gestures {
                actions::COMPACT_HEIGHT + gap
            } else {
                0.
            };
        let unit = (left / width).min((space.height - bar_height - gap - reserved) / height);
        let mut keyboard = col().w(left).gap(gap).items_center().children(tools);
        keyboard = keyboard.child(el().grow(1.).center().child(board(unit)));
        if gestures {
            let old = ui::ROOM.replace(left);
            keyboard = keyboard.child(action_strip(s, p, kb));
            ui::ROOM.set(old);
        }
        return page.child(
            row()
                .grow(1.)
                .min_h(0.)
                .child(keyboard)
                .child(editor(space.width - left, !gestures)),
        );
    }
    if let Some(tools) = tools {
        page = page.child(row().key("tools").h(44.).items_center().child(tools));
    }
    let bar = if separate { 44. + gap } else { 0. };
    let available = (space.height - bar_height - bar - 2. * gap).max(1.);
    let panel_width = space.width.min(picker::WIDTH + 2. * controls::GUTTER);
    let compact = panel_width - 2. * controls::GUTTER < picker::MIN_WIDTH;
    let limit = space.width.max(1.) / width * height;
    let action_height = if kb.features().multi {
        actions::HEIGHT + MARGIN
    } else {
        0.
    };
    let preferred = if compact && macros {
        (available - limit).clamp(420., 540.)
    } else if compact {
        (available - limit).max(available * 0.6).min(540.)
    } else if macros {
        (action_height + picker::COMPACT).max(super::macros::PREFERRED_HEIGHT)
    } else {
        action_height + picker::COMPACT
    };
    let minimum = (available * 0.25)
        .min(height * if macros { 12. } else { 16. })
        .min(limit);
    let board_height = (available - preferred).clamp(minimum, limit);
    let unit = (board_height / height).max(1.);
    let lower = editor(panel_width, true)
        .max_h(preferred + gap)
        .self_center()
        .grow(1.)
        .pt(gap);
    page.child(
        col()
            .grow(1.)
            .min_h(0.)
            .justify_center()
            .child(board(unit))
            .child(lower),
    )
}

/// The selected key's actions and the picker.
fn action_strip(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let code = s.ui.selected.map(|i| kb.key(s.ui.layer, i));
    let shared = code.map_or(0, |c| match kc::decode(c) {
        kc::Action::MultiAction(_) => kb.uses(c).saturating_sub(1),
        _ => 0,
    });
    let chosen = (!s.picking_result()).then_some(s.ui.slot);
    actions::strip(p, code.map(|c| kb.slots(c)), chosen, shared)
}

fn lower(s: &State, p: &Palette, kb: &Keyboard, gestures: bool) -> El {
    let features = kb.features();
    let compact = picker::compact();
    let mut panel = col().gap(if compact { 8. } else { MARGIN });
    if gestures
        && features.multi
        && !(compact && (s.coloring() || s.editing_chord() || s.picking_result()))
    {
        panel = panel.child(action_strip(s, p, kb));
    }
    panel.child(picker::with_extras(
        s,
        p,
        s.picked(),
        picker::Extras {
            colors: features.lighting.then(|| {
                if s.coloring() {
                    colour::panel(s, p, kb)
                } else {
                    el()
                }
            }),
            chords: features.chords.then(|| chords(s, p, kb)),
        },
    ))
}
