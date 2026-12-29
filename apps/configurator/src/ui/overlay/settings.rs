use super::*;
use crate::app::overlay::{
    Calculation, DisplayChoice, KeyMode, Keys, Mode, Options, Speed, SpeedMode,
};
use rune_kit::{ColorPicker, Hsv};

const CARD_INSET: f32 = 15.;
const SECTION_GAP: f32 = 12.;
const COLUMN_GAP: f32 = 16.;
const MIN_SETTINGS_WIDTH: f32 = 470.;

fn field(p: &Palette, label: &str, hint: &str, value: &str, control: El) -> El {
    let name = surface::setting_name(p, label, hint, p.text);
    let reading = (!value.is_empty()).then(|| text(value).font(theme::STRONG).color(p.accent_soft));
    if crate::ui::room() < 600. {
        let header = row()
            .w_full()
            .items_center()
            .gap(8.)
            .child(name)
            .child(el().grow(1.))
            .children(reading);
        col()
            .w_full()
            .gap(6.)
            .child(header)
            .child(row().w_full().child(control))
    } else {
        row()
            .w_full()
            .gap(12.)
            .items_center()
            .child(col().w(154.).child(name))
            .child(control)
            .children(reading.map(|value| row().w(72.).justify_end().child(value)))
    }
}

fn adjustment(
    p: &Palette,
    (id, label, hint): (&str, &str, &str),
    value: u16,
    (min, max): (u16, u16),
    display: String,
    set: impl Fn(&mut Options, u16) + Copy + 'static,
) -> El {
    let span = f32::from(max - min);
    let slider = controls::slider(
        p,
        format!("overlay/{id}"),
        label,
        f32::from(value - min) / span,
        move |s, fraction, _| s.change_overlay(|o| set(o, min + (fraction * span).round() as u16)),
        move |s, by, _| {
            s.change_overlay(|o| {
                set(
                    o,
                    (i32::from(value) + by).clamp(min.into(), max.into()) as u16,
                )
            })
        },
    );
    field(p, label, hint, &display, slider)
}

fn timing(
    p: &Palette,
    label: (&str, &str, &str),
    ms: u16,
    max: u16,
    set: impl Fn(&mut Options, u16) + Copy + 'static,
) -> El {
    let display = if ms == 0 {
        tr!("overlay.instant").to_owned()
    } else {
        tr!("units.milliseconds", ms = ms)
    };
    adjustment(p, label, ms, (0, max), display, set)
}

fn background(s: &State, p: &Palette) -> El {
    let desktop = &s.manager.desktop;
    let view = desktop.selected;
    let current = desktop.options.appearance(view).background;
    let hsv = desktop.background_edit[view.index()].unwrap_or_else(|| match current {
        Background::Custom(rgb) => Hsv::from_srgb8(rgb),
        _ => Hsv::from_color(p.panel),
    });
    let custom = match current {
        Background::Custom(_) => current,
        _ => Background::Custom(hsv.to_srgb8()),
    };
    let mut choices = row().items_center().gap(6.).flex_wrap();
    for (id, label, background) in [
        ("overlay/none", tr!("overlay.none"), Background::None),
        ("overlay/theme", tr!("actions.theme"), Background::Theme),
        ("overlay/custom", tr!("overlay.custom"), custom),
    ] {
        choices = choices.child(controls::chip(
            p,
            id,
            label,
            current == background,
            true,
            move |s| {
                if current == custom {
                    s.manager.desktop.background_edit[view.index()] = Some(hsv);
                }
                s.change_overlay(|o| o.appearance_mut(view).background = background);
            },
        ));
    }
    if current == custom {
        choices = choices.child(
            el().size(30., 30.)
                .radius(6.)
                .border(1., p.line)
                .fill(hsv.to_color()),
        );
    }
    let mut editor = col().gap(10.).shrink().child(choices);
    if current == custom {
        let apply = |s: &mut State, hsv: Hsv| {
            let view = s.manager.desktop.selected;
            s.manager.desktop.background_edit[view.index()] = Some(hsv);
            s.change_overlay(|o| {
                o.appearance_mut(view).background = Background::Custom(hsv.to_srgb8())
            });
        };
        let width = (crate::ui::room() - 90.).clamp(160., 245.);
        editor = editor.child(
            controls::colour_picker(
                ColorPicker::new(hsv)
                    .size(width, 128.)
                    .on_change(move |s: &mut State, hsv, _| {
                        s.manager.desktop.background_edit[view.index()] = Some(hsv)
                    })
                    .on_commit(move |s: &mut State, hsv, _| apply(s, hsv))
                    .build(&p.kit()),
                hsv,
                apply,
            )
            .key("overlay/background-picker"),
        );
    }
    field(
        p,
        tr!("overlay.background"),
        tr!("overlay.background_help"),
        "",
        editor,
    )
}

fn display_choices(s: &State, p: &Palette) -> El {
    let d = &s.manager.desktop;
    let view = d.selected;
    let current = d.options.appearance(view).display;
    let mut choices = row().gap(6.).flex_wrap().shrink();
    for (id, label, choice) in [
        (
            "Follow Cursor",
            tr!("overlay.follow_cursor"),
            DisplayChoice::Cursor,
        ),
        ("Primary", tr!("overlay.primary"), DisplayChoice::Primary),
    ] {
        choices = choices.child(controls::chip(
            p,
            format!("overlay/{id}"),
            label,
            current == choice,
            true,
            move |s| s.pin_overlay(view, choice),
        ));
    }
    let mut disconnected = matches!(current, DisplayChoice::Monitor(_));
    for (i, display) in d.displays.iter().enumerate() {
        let choice = d.monitor_choice(i);
        disconnected &= current != choice;
        choices = choices.child(
            controls::chip(
                p,
                format!("overlay/monitor/{i}"),
                &screen_label(i, display),
                current == choice,
                true,
                move |s| s.pin_overlay(view, choice),
            )
            .help(screen_name(i, display)),
        );
    }
    if disconnected {
        choices = choices.child(
            text(tr!("overlay.disconnected"))
                .font(theme::BODY)
                .color(p.warn),
        );
    }
    choices
}

fn choice<T: Copy + PartialEq + std::fmt::Debug + 'static>(
    p: &Palette,
    id: &str,
    current: T,
    values: &[(T, &str)],
    set: fn(&mut Options, T),
) -> El {
    let mut list = row().gap(6.).flex_wrap().shrink();
    for &(value, label) in values {
        list = list.child(controls::chip(
            p,
            format!("overlay/{id}/{value:?}"),
            label,
            current == value,
            true,
            move |s| s.change_overlay(|o| set(o, value)),
        ));
    }
    list
}

fn speed_controls(p: &Palette, options: Options) -> El {
    let speed = options.speed;
    let modes = choice(
        p,
        "speed",
        speed.mode,
        &[
            (SpeedMode::Off, tr!("overlay.off")),
            (SpeedMode::Typing, tr!("overlay.while_typing")),
            (SpeedMode::Always, tr!("overlay.always")),
        ],
        |o, m| o.speed.mode = m,
    );
    let calc = choice(
        p,
        "calculation",
        speed.calculation,
        &[
            (Calculation::Bursts, tr!("overlay.bursts")),
            (Calculation::Continuous, tr!("overlay.continuous")),
            (Calculation::Active, tr!("overlay.active_time")),
        ],
        |o, v| o.speed.calculation = v,
    );
    let mut content = col()
        .gap(14.)
        .child(field(
            p,
            tr!("overlay.show_overlay"),
            tr!("overlay.speed_help"),
            "",
            modes,
        ))
        .child(field(
            p,
            tr!("overlay.calculation"),
            tr!("overlay.calculation_help"),
            "",
            calc,
        ))
        .child(adjustment(
            p,
            ("window", tr!("overlay.window"), tr!("overlay.window_help")),
            speed.window,
            Speed::WINDOW,
            tr!("overlay.seconds", count = speed.window),
            |o, v| o.speed.window = v,
        ))
        .child(adjustment(
            p,
            (
                "history",
                tr!("overlay.history"),
                tr!("overlay.history_help"),
            ),
            speed.history,
            Speed::HISTORY,
            tr!("overlay.seconds", count = speed.history),
            |o, v| o.speed.history = v,
        ));
    if speed.mode == SpeedMode::Typing {
        content = content
            .child(adjustment(
                p,
                (
                    "threshold",
                    tr!("overlay.show_after"),
                    tr!("overlay.show_after_help"),
                ),
                speed.threshold,
                Speed::THRESHOLD,
                speed.threshold.to_string(),
                |o, v| o.speed.threshold = v,
            ))
            .child(adjustment(
                p,
                (
                    "idle",
                    tr!("overlay.hide_after"),
                    tr!("overlay.hide_after_help"),
                ),
                speed.idle,
                Speed::IDLE,
                tr!("overlay.seconds", count = speed.idle),
                |o, v| o.speed.idle = v,
            ));
    }
    content
}

fn keys_controls(p: &Palette, options: Options) -> El {
    let keys = options.keys;
    let modes = choice(
        p,
        "keys",
        keys.mode,
        &[
            (KeyMode::Off, tr!("overlay.off")),
            (KeyMode::Shortcuts, tr!("overlay.shortcuts")),
            (KeyMode::All, tr!("overlay.all_keys")),
        ],
        |o, m| o.keys.mode = m,
    );
    col()
        .gap(14.)
        .child(field(
            p,
            tr!("overlay.show_overlay"),
            tr!("overlay.keys_help"),
            "",
            modes,
        ))
        .child(
            text(tr!("overlay.privacy"))
                .font(theme::BODY)
                .color(if keys.mode == KeyMode::All {
                    p.warn
                } else {
                    p.muted
                })
                .wrap()
                .w_full()
                .key("overlay/privacy"),
        )
        .child(adjustment(
            p,
            (
                "limit",
                tr!("overlay.max_strokes"),
                tr!("overlay.max_strokes_help"),
            ),
            keys.limit,
            Keys::LIMIT,
            keys.limit.to_string(),
            |o, v| o.keys.limit = v,
        ))
        .child(adjustment(
            p,
            (
                "timeout",
                tr!("overlay.hide_after"),
                tr!("overlay.hide_after_help"),
            ),
            keys.timeout_ms,
            Keys::TIMEOUT_MS,
            tr!("units.milliseconds", ms = keys.timeout_ms),
            |o, v| o.keys.timeout_ms = v,
        ))
}

fn layer_controls(p: &Palette, options: Options) -> El {
    let mut modes = row().gap(6.).flex_wrap().shrink();
    for mode in Mode::ALL {
        modes = modes.child(controls::chip(
            p,
            mode.id(),
            mode.label(),
            options.mode == mode,
            true,
            move |s| s.change_overlay(|o| o.mode = mode),
        ));
    }
    let hint = match options.mode {
        Mode::Off => tr!("overlay.off_help"),
        Mode::Always => tr!("overlay.always_help"),
        Mode::Layers => tr!("overlay.layers_help"),
    };

    col()
        .gap(12.)
        .child(field(p, tr!("overlay.show_overlay"), hint, "", modes))
        .children((options.mode == Mode::Layers).then(|| {
            controls::check(
                p,
                "overlay/include-persistent",
                tr!("overlay.include_persistent"),
                tr!("overlay.include_persistent_help"),
                options.include_persistent,
                true,
                |s| s.change_overlay(|o| o.include_persistent = !o.include_persistent),
            )
        }))
}

fn appearance(s: &State, p: &Palette, view: View, a: &Appearance) -> El {
    let controls = col()
        .gap(14.)
        .child(adjustment(
            p,
            (
                "Opacity",
                tr!("overlay.opacity"),
                tr!("overlay.opacity_help"),
            ),
            a.opacity,
            Appearance::OPACITY,
            tr!("units.percent", value = a.opacity),
            move |o, v| o.appearance_mut(view).opacity = v,
        ))
        .child(background(s, p));
    surface::card(p, tr!("overlay.overlay_appearance"), controls).key("overlay/appearance")
}

fn timings(p: &Palette, view: View, a: &Appearance) -> El {
    let controls = col()
        .gap(14.)
        .child(timing(
            p,
            ("Delay", tr!("overlay.delay"), tr!("overlay.delay_help")),
            a.show_delay_ms,
            Appearance::MAX_DELAY_MS,
            move |o, v| o.appearance_mut(view).show_delay_ms = v,
        ))
        .child(timing(
            p,
            (
                "Fade in",
                tr!("overlay.fade_in"),
                tr!("overlay.fade_in_help"),
            ),
            a.fade_in_ms,
            Appearance::MAX_FADE_MS,
            move |o, v| o.appearance_mut(view).fade_in_ms = v,
        ))
        .child(timing(
            p,
            (
                "Fade out",
                tr!("overlay.fade_out"),
                tr!("overlay.fade_out_help"),
            ),
            a.fade_out_ms,
            Appearance::MAX_FADE_MS,
            move |o, v| o.appearance_mut(view).fade_out_ms = v,
        ));
    surface::card(p, tr!("overlay.timing"), controls).key("overlay/timing")
}

fn tabs(s: &State, p: &Palette) -> El {
    let d = &s.manager.desktop;
    let mut tabs = row().items_center().gap(6.).flex_wrap().w_full();
    for v in View::ALL {
        tabs = tabs.child(controls::chip(
            p,
            format!("overlay/view/{v:?}"),
            v.label(),
            d.selected == v,
            true,
            move |s| s.manager.desktop.select_view(v),
        ));
    }
    tabs.child(el().grow(1.))
        .children((!d.options.enabled && d.options.any()).then(|| {
            controls::outline(
                p,
                "overlay/resume",
                tr!("overlay.enabled"),
                true,
                State::toggle_overlay,
            )
            .help(tr!("overlay.master_help"))
        }))
        .child(
            controls::button(
                p,
                "overlay/preview",
                tr!("overlay.preview_for_3s"),
                true,
                false,
            )
            .on_press(State::preview_overlay),
        )
}

fn screen_label(i: usize, display: &rune::Display) -> String {
    match display.name.as_deref() {
        Some(name) if !name.is_empty() && name.chars().count() <= 12 => {
            format!("{} · {name}", i + 1)
        }
        _ => tr!("overlay.display_number", number = i + 1),
    }
}

fn screen_name(i: usize, display: &rune::Display) -> String {
    let name = tr!("overlay.display_number", number = i + 1);
    match display.name.as_deref() {
        Some(label) if !label.is_empty() => format!("{name} ({label})"),
        _ => name,
    }
}

const SCREEN_ROW: f32 = 42.;

fn layout_screens(s: &State, p: &Palette, width: f32) -> El {
    use controls::Scroll;
    let d = &s.manager.desktop;
    let selected = d.editing(d.selected);
    let follow = d.options.appearance(d.selected).display == DisplayChoice::Cursor;
    let mut choices = row().items_center().gap(6.);
    let wide = width >= 200. + d.displays.len() as f32 * 120.;
    for (i, display) in d.displays.iter().enumerate() {
        let current = selected == Some(i);
        let (w, h) = display.size;
        let label = format!("{} · {w} × {h}", screen_name(i, display));
        if !follow {
            if current {
                choices = choices.child(text(label).font(theme::STRONG).color(p.soft));
            }
            continue;
        }
        let name = if wide {
            screen_label(i, display)
        } else {
            (i + 1).to_string()
        };
        let ink = if current { p.on_selected } else { p.soft };
        let icon = el()
            .size(
                if w >= h { 16. } else { 10. },
                if w <= h { 16. } else { 10. },
            )
            .radius(2.)
            .border(1.5, ink);
        let shown = row()
            .items_center()
            .gap(6.)
            .child(icon)
            .child(text(name).font(theme::BODY).color(ink));
        let choice = d.monitor_choice(i);
        choices = choices.child(
            controls::chip_with(
                p,
                format!("overlay/edit-screen/{i}"),
                &label,
                shown,
                current,
                true,
                move |s| s.edit_screen(choice),
            )
            .help(label),
        );
    }
    row()
        .w_full()
        .key("overlay/layout-screens")
        .h(SCREEN_ROW)
        .gap(12.)
        .child(
            surface::setting_name(
                p,
                tr!("overlay.layout_for"),
                if follow {
                    tr!("overlay.layout_for_help")
                } else {
                    tr!("overlay.display_help")
                },
                p.text,
            )
            .h(30.),
        )
        .child(choices.min_w(0.).shrink().horizontal(p))
}

fn placement(s: &State, p: &Palette, width: f32, height: f32) -> El {
    let view = s.manager.desktop.selected;
    let title = row()
        .w_full()
        .items_center()
        .gap(8.)
        .flex_wrap()
        .child(surface::setting_name(
            p,
            tr!("overlay.position"),
            tr!("overlay.layout_help"),
            p.soft,
        ))
        .child(el().grow(1.))
        .child(controls::outline(
            p,
            "overlay/reset",
            tr!("overlay.reset_position"),
            true,
            move |s| s.position_overlay(view, *Options::default().appearance(view)),
        ));
    let screens = (s.manager.desktop.displays.len() > 1).then(|| layout_screens(s, p, width));
    let canvas = editor::editor(s, p, width - 2. * CARD_INSET, height).key("overlay/diagram");
    surface::card(
        p,
        "",
        col()
            .gap(SECTION_GAP)
            .child(title)
            .children(screens)
            .child(canvas),
    )
    .key("overlay/placement")
}

fn view_controls(s: &State, p: &Palette, view: View) -> El {
    let options = s.manager.desktop.options;
    let controls = match view {
        View::Layer => layer_controls(p, options),
        View::Keys => keys_controls(p, options),
        View::Speed => speed_controls(p, options),
    };
    let title = row()
        .w_full()
        .items_center()
        .gap(8.)
        .flex_wrap()
        .child(text(view.label()).font(theme::HEADING).color(p.soft))
        .child(el().grow(1.))
        .child(controls::outline(
            p,
            "overlay/defaults",
            tr!("preferences.restore_defaults"),
            true,
            move |s| s.reset_overlay(view),
        ));
    surface::card(
        p,
        "",
        col().gap(14.).child(title).child(controls).child(field(
            p,
            tr!("overlay.display"),
            tr!("overlay.display_help"),
            "",
            display_choices(s, p),
        )),
    )
    .key(format!("overlay/options/{view:?}"))
}

pub(crate) fn settings(s: &State, p: &Palette, height: f32) -> El {
    use controls::Scroll;
    let d = &s.manager.desktop;
    let view = d.selected;
    let a = d.options.appearance(view);
    let width = crate::ui::room() - 2.;
    let split = width >= 820. && height >= 390.;
    let height = height.clamp(120., 1440.);
    let header = p.button_height() + SECTION_GAP;
    let available = height - header;
    let placement_height = if split {
        available
    } else {
        available.clamp(410., 1200.)
    };
    let selector_height = if d.displays.len() > 1 {
        SCREEN_ROW + SECTION_GAP
    } else {
        0.
    };
    let canvas_height = placement_height - header - 2. * CARD_INSET - selector_height;
    let screen = d.screen(view);
    let left = if split {
        let ideal = (canvas_height - 2. * editor::HANDLE_MARGIN) * screen.0 / screen.1
            + 2. * (CARD_INSET + editor::HANDLE_MARGIN);
        ideal
            .clamp(width * 0.42, width * 0.54)
            .min(width - COLUMN_GAP - MIN_SETTINGS_WIDTH)
            .round()
    } else {
        width - controls::GUTTER
    };
    let placement = placement(s, p, left, canvas_height);
    let mut settings = col().w_full().gap(14.).child(view_controls(s, p, view));
    let fixed = if split {
        Some(col().w(left).child(placement))
    } else {
        settings = settings.child(placement);
        None
    };
    settings = settings
        .child(appearance(s, p, view, a))
        .child(timings(p, view, a));
    if view == View::Layer {
        settings = virtual_layers(settings, s, p);
    }
    let scroll = col()
        .key(if split {
            format!("overlay/settings/{view:?}")
        } else {
            "overlay/settings/stacked".into()
        })
        .w(if split {
            width - left - COLUMN_GAP
        } else {
            width
        })
        .max_h(available)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .child(settings)
        .vertical(p);
    col()
        .w_full()
        .max_h(height)
        .min_h(0.)
        .shrink()
        .gap(SECTION_GAP)
        .child(tabs(s, p))
        .child(
            row()
                .w_full()
                .gap(COLUMN_GAP)
                .min_h(0.)
                .max_h(available)
                .shrink()
                .children(fixed)
                .child(scroll),
        )
}

fn virtual_layers(mut content: El, s: &State, p: &Palette) -> El {
    for session in s.sessions().filter(|s| s.simulated()) {
        let Some(kb) = session.ready() else { continue };
        let Some(layout) = kb.layout else { continue };
        let id = session.id;
        let preview = col()
            .gap(12.)
            .child(surface::note(
                p,
                tr!("overlay.choose_a_layer_then_preview_it_above"),
            ))
            .child(layer_chips(
                p,
                kb,
                kb.active_layer.unwrap_or_default(),
                &format!("overlay/layer/{id}"),
                move |s, layer| s.route(id, move |keyboard| keyboard.select_layer(layer)),
            ));
        content = content.child(
            surface::card(
                p,
                &tr!(
                    "overlay.try_it_on_a_virtual_layout_display_name",
                    layout_display_name = layout.display_name
                ),
                preview,
            )
            .key(format!("overlay/virtual/{id}")),
        );
    }
    content
}
