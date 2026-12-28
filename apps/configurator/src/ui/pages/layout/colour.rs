use crate::app::{
    Keyboard, State,
    colour::{Input, preview},
};
use crate::ui::{
    self,
    components::{Icon, controls, picker::compact as touch_picker},
    theme::{self, Palette},
};
use rune::{Color, El, col, el, row, text, text_input};
use rune_kit::{ColorPicker, headless::Slider};

fn field(s: &State, p: &Palette, input: Input, name: &'static str, key: String, height: f32) -> El {
    let editor = &s.ui.colour_editor;
    let (edit, mode) = match input {
        Input::Channel(i) => (&editor.levels[i], rune::InputMode::Numeric),
        Input::Hex => (&editor.hex, rune::InputMode::Text),
    };
    let invalid = editor.invalid(input);
    text_input(edit, theme::BODY)
        .key(key)
        .label(name)
        .input_mode(mode)
        .select_all_on_focus(true)
        .color(p.text)
        .px(8.)
        .h(height)
        .py((height - 16.) / 2.)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .border(1., if invalid { p.bad } else { p.line })
        .hover_border(if invalid { p.bad } else { p.soft })
        .focus_border(if invalid { p.bad } else { p.accent })
        .on_edit(move |s: &mut State| s.ui.colour_editor.field(input))
        .on_input_change(move |s: &mut State, _| {
            s.ui.colour_editor.type_value(input);
        })
        .on_input_key(|s: &mut State, event, _| {
            if event.key == rune::Key::Escape {
                s.choose_color(s.ui.color);
                return true;
            }
            false
        })
        .on_submit(move |s: &mut State, _| s.finish_colour(input))
        .on_focus_change(move |s: &mut State, focused, _| {
            if !focused {
                s.finish_colour(input);
            }
        })
}

fn slider(s: &State, id: &str, name: &'static str, i: usize) -> El {
    let editor = &s.ui.colour_editor;
    let max = f32::from(editor.maximum(i));
    let value = f32::from(editor.values()[i]);
    let fraction = value / max;
    let stops: [_; 7] = std::array::from_fn(|n| {
        let t = n as f32 / 6.;
        (t, editor.gradient(i, t))
    });
    let track = row()
        .w_full()
        .h(10.)
        .radius(5.)
        .linear_gradient(std::f32::consts::FRAC_PI_2, stops)
        .items_center()
        .child(el().w_frac(fraction))
        .child(
            el().size(16., 16.)
                .ml(-8.)
                .radius(8.)
                .border(2., Color::WHITE)
                .outline(1., 0., Color::BLACK.alpha(0.55))
                .fill(editor.gradient(i, fraction)),
        );
    let slider = Slider::new(format!("color-{}", id.to_lowercase()), value)
        .label(name)
        .range(0.0..=max)
        .step(1.)
        .keyboard_step(1.)
        .content(
            row()
                .grow(1.)
                .h(if touch_picker() { 38. } else { 26. })
                .items_center()
                .child(track),
        )
        .on_change(move |s: &mut State, value, done| {
            s.drag_colour(|editor| editor.channel(i, value as u16));
            if done {
                s.finish_colour_drag(false);
            }
        })
        .build()
        .on_drag(
            move |s: &mut State, d: &mut rune::Drag, tx: &mut rune::Tx| {
                if d.cancelled() {
                    s.finish_colour_drag(true);
                    return;
                }
                if d.w > 0. {
                    let [x, _] = controls::drag_position(d, tx.mods().shift, [fraction, 0.]);
                    let level = (x / d.w * max).round() as u16;
                    s.drag_colour(|editor| editor.channel(i, level));
                }
                if matches!(d.phase, rune::Phase::Up) {
                    s.finish_colour_drag(false);
                }
            },
        );
    controls::fine_arrows(slider, move |s, x, y| {
        let level = (value + (x + y) as f32).clamp(0., max) as u16;
        s.drag_colour(|editor| editor.channel(i, level));
        s.finish_colour_drag(false);
    })
}

fn picker(s: &State, p: &Palette, white: bool) -> El {
    let wide = ui::room() >= 1024.;
    let stacked = ui::room() < 566.;
    let compact = !wide && !touch_picker();
    let width = if stacked {
        ui::room() - 32.
    } else if touch_picker() {
        (ui::room() * 0.41).max(250.)
    } else {
        250.
    };
    let spectrum_width = if wide {
        (ui::room() - 874.).min(width)
    } else {
        width
    };
    let height = if wide {
        196.
    } else if !compact {
        144.
    } else if white {
        78.
    } else {
        108.
    };
    let spectrum = controls::colour_picker(
        ColorPicker::new(s.ui.colour_editor.hsv)
            .size(spectrum_width, height)
            .on_change(|s: &mut State, hsv, _| s.drag_colour(|editor| editor.spectrum(hsv)))
            .on_commit(|s: &mut State, _, _| s.finish_colour_drag(false))
            .on_cancel(|s: &mut State, _, _| s.finish_colour_drag(true))
            .build(&p.kit()),
        s.ui.colour_editor.hsv,
        |s, hsv| {
            s.drag_colour(|editor| editor.spectrum(hsv));
            s.finish_colour_drag(false);
        },
    )
    .key("color-picker");
    let editor = &s.ui.colour_editor;
    let hsl = editor.using_hsl();
    let channels = if hsl {
        [
            ("Hue", tr!("colour.hue")),
            ("Saturation", tr!("colour.saturation")),
            ("Lightness", tr!("colour.lightness")),
            ("White", tr!("colour.white")),
        ]
    } else {
        [
            ("Red", tr!("colour.red")),
            ("Green", tr!("colour.green")),
            ("Blue", tr!("colour.blue")),
            ("White", tr!("colour.white")),
        ]
    };
    let mut controls = col().w(width).gap(if compact { 4. } else { 8. });
    if wide {
        controls = controls.h(height + 24.).justify_between();
    }
    let h = if compact {
        26.
    } else if touch_picker() {
        40.
    } else {
        34.
    };
    for (i, (id, name)) in channels
        .into_iter()
        .take(if white { 4 } else { 3 })
        .enumerate()
    {
        let unit = match (hsl, i) {
            (true, 0) => "°",
            (true, 1 | 2) => "%",
            _ => "",
        };
        controls = controls.child(
            row()
                .items_center()
                .gap(12.)
                .child(
                    el().w(14.)
                        .child(text(&id[..1]).font(theme::STRONG).color(p.text)),
                )
                .child(slider(s, id, name, i))
                .child(
                    field(s, p, Input::Channel(i), name, format!("color-value/{i}"), h)
                        .w(46.)
                        .pr(if unit.is_empty() { 8. } else { 14. })
                        .help(tr!(
                            "colour.name_from_0_to_maximum_unit",
                            name = name,
                            maximum = editor.maximum(i),
                            unit = unit
                        ))
                        .children((!unit.is_empty()).then(|| {
                            text(unit)
                                .font(theme::TINY)
                                .color(p.muted)
                                .absolute(31., (h - 12.) / 2.)
                        })),
                ),
        );
    }
    let mut mode = row().gap(2.).padding(2.).radius(theme::RADIUS).fill(p.well);
    for (enabled, label, key) in [
        (false, if white { "RGBW" } else { "RGB" }, "color-rgb"),
        (true, "HSL", "color-hsl"),
    ] {
        let active = enabled == hsl;
        mode = mode.child(
            el().key(key)
                .role("button")
                .label(label)
                .focusable(true)
                .checked(active)
                .center()
                .h(h - 4.)
                .px(if width < 240. { 3. } else { 6. })
                .radius(4.)
                .fill(if active { p.selected } else { p.well.alpha(0.) })
                .hover_fill(p.option_hover(active))
                .child(text(label).font(theme::SMALL).color(if active {
                    p.on_selected
                } else {
                    p.soft
                }))
                .on_press(move |s: &mut State| {
                    if !active {
                        s.ui.colour_editor.set_hsl(enabled);
                    }
                }),
        );
    }
    let code = row()
        .gap(6.)
        .items_center()
        .child(mode)
        .child(
            field(
                s,
                p,
                Input::Hex,
                if white {
                    tr!("colour.hex_rrggbbww")
                } else {
                    tr!("colour.hex_rrggbb")
                },
                "color-hex".into(),
                h,
            )
            .grow(1.)
            .help(if white {
                tr!("colour.use_rrggbbww_or_enter_rrggbb_to_keep")
            } else {
                tr!("colour.use_rrggbb")
            }),
        )
        .child(
            swatch(p, preview(editor.channels()), false)
                .size(h, h)
                .key("color-preview"),
        );
    let layout = if wide {
        row().gap(24.)
    } else {
        col().gap(if compact { 6. } else { 12. })
    };
    layout.child(spectrum).child(controls.child(code))
}

fn swatch(p: &Palette, [r, g, b]: [u8; 3], selected: bool) -> El {
    let fill = Color::srgb_u8(r, g, b);
    let base = el()
        .h(if touch_picker() { 42. } else { 32. })
        .radius(theme::RADIUS)
        .fill(fill);
    if !selected {
        return base.border(1., p.line);
    }
    let ink = if fill.luminance() > 0.18 {
        Color::BLACK
    } else {
        Color::WHITE
    };
    base.center().border(2., p.text).child(
        el().size(18., 18.).shape(
            rune::Shape::new()
                .stroke_svg("M5 12l5 5L20 7", 2.6, rune::LineCap::Round, ink)
                .view_box(24., 24.),
        ),
    )
}

fn target(
    p: &Palette,
    kb: &Keyboard,
    layer: u8,
    key: String,
    label: &str,
    leds: impl Iterator<Item = u16>,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let mut colours = Vec::new();
    for entry in leds.filter_map(|led| kb.led_entry(layer, led)) {
        let rgb = kb.shown(entry);
        if !colours.contains(&rgb) {
            colours.push(rgb);
        }
    }
    let compact = (566. ..652.).contains(&ui::room());
    let sample = row()
        .size(if compact { 18. } else { 28. }, 18.)
        .radius(5.)
        .clip_rounded(5.)
        .outline(1., 0., p.line)
        .children(
            colours
                .into_iter()
                .map(|[r, g, b]| el().grow(1.).fill(Color::srgb_u8(r, g, b))),
        );
    let button = controls::tile(p, key, label, sample, false, true, action)
        .min_w(0.)
        .min_h(if touch_picker() { 48. } else { 40. })
        .hover_border(p.accent_soft)
        .help(tr!(
            "colour.paint_label_with_the_selected_color_on",
            label = label
        ));
    if compact {
        button.px(5.).gap(5.)
    } else {
        button
    }
}

fn paint(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let Some(layout) = kb.layout else { return el() };
    let keys = layout.keys.iter().filter_map(|key| key.led);
    let mut targets = el()
        .w_full()
        .equal_columns(if layout.strips.is_empty() { 1 } else { 2 })
        .gap(6.)
        .child(target(
            p,
            kb,
            s.ui.layer,
            "paint/keys".into(),
            tr!("colour.all_keys"),
            keys,
            State::paint_keys,
        ));
    let mut strips: Vec<_> = layout.strips.iter().enumerate().collect();
    strips.sort_by_key(|(_, strip)| !strip.outline.is_empty());
    for (i, strip) in strips {
        let leds = strip.first..strip.first + strip.count;
        targets = targets.child(target(
            p,
            kb,
            s.ui.layer,
            format!("paint/strip/{i}"),
            strip.name,
            leds,
            move |s| s.paint_strip(i),
        ));
    }
    targets
}

pub(super) fn panel(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let heading = |icon: Icon, title: &'static str, hint: &'static str| {
        row()
            .items_center()
            .gap(6.)
            .child(icon.draw(icon.ink(p), 18.))
            .child(text(title).font(theme::STRONG).color(p.text).grow(1.))
            .child(
                text(hint)
                    .font(theme::SMALL)
                    .color(p.muted)
                    .shrink()
                    .truncate(),
            )
    };
    let tablet = touch_picker() && ui::room() >= 566.;
    let palette = el()
        .w_full()
        .equal_columns(if ui::room() < 328. || tablet { 4 } else { 8 })
        .gap(6.)
        .children((0..kb.palette_len() as u8).map(|entry| {
            let selected = entry == s.ui.color;
            swatch(p, kb.shown(entry), selected)
                .key(format!("color/{entry}"))
                .role("button")
                .label(tr!("colour.color_number", number = entry + 1))
                .checked(selected)
                .focusable(true)
                .hover_border(p.text)
                .on_press(move |s: &mut State| s.choose_color(entry))
        }));
    (if ui::room() < 566. { col() } else { row() })
        .key("colors")
        .gap(if ui::narrow() { 14. } else { 20. })
        .px(10.)
        .child(picker(s, p, kb.white()))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(8.)
                .child(heading(
                    Icon::Colors,
                    tr!("colour.palette"),
                    tr!("colour.shared_across_layers"),
                ))
                .child(palette)
                .child(
                    heading(
                        Icon::Paint,
                        tr!("colour.paint"),
                        tr!("colour.current_layer"),
                    )
                    .mt(4.),
                )
                .child(paint(s, p, kb))
                .child(
                    text(tr!("colour.select_a_key_or_led_to_paint"))
                        .font(theme::SMALL)
                        .color(p.soft)
                        .wrap(),
                ),
        )
}
