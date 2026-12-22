//! Settings: every scalar the firmware reports, grouped and labelled.

use super::devices::battery_cards;
use super::layout::layer_chips;
use crate::app::{Keyboard, PrefsTab, State};
use crate::model::settings::{self, Control, Section, Setting};
use crate::ui::components::{controls, keyboard, surface};
use crate::ui::pages::body;
use crate::ui::theme::{self, Palette};
use keyboard_lighting::EFFECTS;
use rune::{El, col, el, row, text};

fn control(
    p: &Palette,
    kb: &Keyboard,
    name: &str,
    label: &str,
    shown: &Control,
) -> Option<(String, El)> {
    let (index, scalar) = kb.scalar(name)?;
    let range = (scalar.min, scalar.max);
    let value = scalar.value;
    let shown = *shown;

    Some(match shown {
        Control::Toggle => (
            String::new(),
            row().grow(1.0).child(controls::switch(
                p,
                format!("setting/{name}"),
                label,
                value != 0,
                move |s: &mut State| s.set_scalar(index, u16::from(value == 0)),
            )),
        ),
        Control::Flags(flags) => {
            let mut chips = row().gap(6.).flex_wrap().shrink();
            for &(bit, label) in flags {
                chips = chips.child(controls::chip(
                    p,
                    format!("setting/{name}/{bit}"),
                    label,
                    value & bit != 0,
                    true,
                    move |s: &mut State| s.set_scalar(index, value ^ bit),
                ));
            }
            (String::new(), chips)
        }
        Control::Choice(names) => {
            let mut chips = row().gap(6.0).grow(1.0).flex_wrap().shrink();
            for (i, label) in names.iter().enumerate() {
                chips = chips.child(controls::chip(
                    p,
                    format!("setting/{name}/{i}"),
                    label,
                    usize::from(value) == i,
                    true,
                    move |s: &mut State| s.set_scalar(index, i as u16),
                ));
            }
            (String::new(), chips)
        }
        Control::Slider { min, max, step, .. } => (
            settings::display(&shown, value),
            controls::slider(
                p,
                format!("setting/{name}"),
                label,
                settings::fraction(&shown, range, value),
                move |s: &mut State, f| s.set_scalar(index, settings::at(&shown, range, f)),
                move |s: &mut State, by| {
                    let next = i32::from(value) + by * i32::from(step.max(1));
                    let lo = i32::from(min.max(range.0));
                    let hi = i32::from(max.min(range.1)).max(lo);
                    s.set_scalar(index, next.clamp(lo, hi) as u16);
                },
            ),
        ),
    })
}

fn setting_row(p: &Palette, kb: &Keyboard, setting: &Setting) -> Option<El> {
    if setting.name.starts_with("led.brightnessUG")
        && kb.layout.is_some_and(|layout| layout.strips.is_empty())
    {
        return None;
    }
    if setting.name.ends_with(".wireless") && !kb.has_radio() {
        return None;
    }
    if setting.name == "idleleds.true_sleep_time"
        && kb
            .scalar("idleleds.true_sleep")
            .is_some_and(|(_, s)| s.value == 0)
    {
        return None;
    }
    let (value, control) = control(p, kb, setting.name, setting.label, &setting.control)?;
    Some(match (setting.control, kb.scalar(setting.name)) {
        (shown @ Control::Slider { min, max, .. }, Some((_, scalar))) => surface::slider_row(
            p,
            setting.label,
            setting.hint,
            &value,
            (
                &settings::display(&shown, min.max(scalar.min)),
                &settings::display(&shown, max.min(scalar.max)),
            ),
            control,
        ),
        _ => surface::setting_row(p, setting.label, setting.hint, &value, control),
    })
}

fn section(p: &Palette, kb: &Keyboard, section: Section) -> Option<El> {
    let features = kb.features();
    match section {
        Section::TapHold if !features.multi => return None,
        Section::Mouse if !features.mouse => return None,
        Section::Chords if !features.chords => return None,
        _ => {}
    }
    let mut rows = col().gap(22.0);
    let mut any = false;
    for setting in settings::SETTINGS.iter().filter(|s| s.section == section) {
        if let Some(line) = setting_row(p, kb, setting) {
            rows = rows.child(line);
            any = true;
        }
    }
    if section == Section::Battery
        && features.lighting
        && kb.has_radio()
        && kb
            .scalar("idleleds.true_sleep")
            .is_some_and(|(_, s)| s.value != 0)
        && let Some((_, idle)) = kb.scalar("idleleds.wireless")
        && let Some(setting) = settings::find("idleleds.wireless")
    {
        let note = if idle.value == 0 {
            "Wireless lights stay on when idle. Set an idle timeout in Lighting for automatic sleep.".into()
        } else {
            let time = settings::display(&setting.control, idle.value);
            format!("Wireless lights turn off after {time} of inactivity. Change this in Lighting.")
        };
        rows = rows.child(surface::note(p, note).key("sleep-summary"));
    }
    if section == Section::Radio && kb.scalar("wireless.rf.channelHop").is_some() {
        rows = rows.child(surface::note(p, "Channel hopping is stored for compatibility. It has no effect on the current connection."));
    }
    any.then(|| surface::card(p, section.title(), rows))
}

fn sections(p: &Palette, kb: &Keyboard, list: &[Section]) -> El {
    let mut out = col().gap(16.0);
    for &s in list {
        if let Some(card) = section(p, kb, s) {
            out = out.child(card);
        }
    }
    out
}

fn layers(p: &Palette, kb: &Keyboard) -> El {
    let default = kb.default_layer;
    surface::card(
        p,
        "Layers",
        col().gap(16.0).child(surface::setting_row(
            p,
            "Default layer",
            "The layer the keyboard starts on.",
            "",
            layer_chips(
                p,
                kb,
                default,
                "default-layer",
                move |s: &mut State, layer| s.set_default_layer(layer),
            )
            .shrink()
            .flex_wrap(),
        )),
    )
}

fn lighting(p: &Palette, kb: &Keyboard) -> El {
    let mut chips = row().gap(6.0).flex_wrap().grow(1.0).shrink();
    for (i, name) in EFFECTS.iter().enumerate() {
        chips = chips.child(controls::chip(
            p,
            format!("led-mode/{i}"),
            name,
            usize::from(kb.mode) == i,
            true,
            move |s: &mut State| s.set_mode(i as u8),
        ));
    }
    surface::card(
        p,
        "Effect",
        col().gap(12.0).child(chips).child(surface::note(
            p,
            "Edit individual key colours in the layout editor.",
        )),
    )
}

fn battery(p: &Palette, kb: &Keyboard) -> El {
    let status = match kb.battery_sides() {
        Some(sides) => battery_cards(p, sides),
        None => surface::note(p, "No reading yet."),
    };
    surface::card(p, "Battery level", status)
}

fn scanning(p: &Palette, kb: &Keyboard) -> El {
    let mut rows = col().gap(16.0);
    let interval = kb.keyscan;
    rows = rows.child(surface::setting_row(
        p,
        "Key scan interval",
        "The scan interval requested from the keyboard. The default is 15.",
        &format!("{interval}"),
        controls::slider(
            p,
            "keyscan",
            "Key scan interval",
            (f32::from(interval) - 1.0) / 49.0,
            |s: &mut State, f| s.set_keyscan((1.0 + f * 49.0).round() as u8),
            move |s: &mut State, by| s.set_keyscan((i32::from(interval) + by).clamp(1, 50) as u8),
        ),
    ));
    surface::card(p, "Key scanning", rows)
}

fn other(p: &Palette, kb: &Keyboard) -> Option<El> {
    let mut rows = col().gap(16.);
    let mut any = false;
    for scalar in &kb.scalars {
        if settings::find(&scalar.name).is_some() {
            continue;
        }
        let shown = settings::generic(scalar.min, scalar.max);
        let mut label = String::new();
        for ch in scalar.name.chars() {
            if !ch.is_alphanumeric() {
                label.push(' ');
            } else if label.is_empty() {
                label.push(ch.to_ascii_uppercase());
            } else {
                if ch.is_uppercase() && !label.ends_with(' ') {
                    label.push(' ');
                }
                label.push(ch.to_ascii_lowercase());
            }
        }
        if let Some((value, control)) = control(p, kb, &scalar.name, &label, &shown) {
            any = true;
            rows = rows.child(surface::setting_row(
                p,
                &label,
                &format!("{} to {}", scalar.min, scalar.max),
                &value,
                control,
            ));
        }
    }
    any.then(|| surface::card(p, "Other settings", rows))
}

fn backups(p: &Palette) -> El {
    let button = |key: &str, label: &str, action: fn(&mut State, &mut rune::Tx)| {
        el().key(key.to_string())
            .role("button")
            .label(label)
            .focusable(true)
            .px(16.0)
            .py(8.0)
            .radius(theme::RADIUS)
            .border(1.0, p.faint)
            .hover_fill(p.chip)
            .on_press(action)
            .child(text(label).font(theme::STRONG).color(p.soft))
    };
    let backup = col()
        .gap(12.0)
        .child(surface::note(
            p,
            "Back up your layout, macros, colours and settings. Restoring applies changes immediately. Select Save to keep them.",
        ))
        .child(
            row()
                .gap(10.0).flex_wrap()
                .child(button("backup-save", "Save a backup", State::save_backup))
                .child(button("backup-restore", "Restore a backup", State::open_backup)),
        );
    surface::card(p, "Backups", backup)
}

pub fn view(s: &State, p: &Palette) -> El {
    let Some(kb) = s.ready() else { return el() };
    let features = kb.features();
    let options = [
        (PrefsTab::Keys, "Keyboard", true),
        (PrefsTab::Mouse, "Mouse keys", features.mouse),
        (PrefsTab::Lighting, "Lighting", features.lighting),
        (PrefsTab::Battery, "Battery", kb.has_battery()),
        (PrefsTab::Radio, "Radio", kb.has_radio()),
        (PrefsTab::Backups, "Backups", true),
    ];
    let selected = options
        .iter()
        .find(|&&(tab, _, enabled)| enabled && tab == s.ui.prefs)
        .map_or(PrefsTab::Keys, |item| item.0);
    let caption = |line: &str| {
        col()
            .w_full()
            .gap(8.0)
            .pt(14.0)
            .child(text(line.to_owned()).font(theme::SMALL).color(p.muted))
            .child(el().w_full().h(1.0).fill(p.line))
    };
    let narrow = crate::ui::narrow();
    let mut tabs = if narrow {
        row().w_full().gap(6.).flex_wrap()
    } else {
        col()
            .w(256.)
            .gap(4.)
            .padding(20.)
            .radius(theme::CARD_RADIUS)
            .linear_gradient(200.0, [(0.0, p.glow), (0.55, p.card)])
    };
    if !narrow {
        if let Some(layout) = kb.layout {
            tabs = tabs
                .child(el().w_full().center().pb(10.).child(keyboard::thumbnail(
                    p,
                    layout,
                    [216., 100.],
                    Some(kb),
                )))
                .child(text(layout.name).font(theme::BIG).color(p.text))
                .child(
                    text(format!(
                        "{} keys · {} layers",
                        layout.keys.len(),
                        kb.layers()
                    ))
                    .font(theme::SMALL)
                    .color(p.soft),
                );
        }
        tabs = tabs.child(caption("DEVICE SETTINGS"));
    }
    for (tab, title, offered) in options {
        if !offered {
            continue;
        }
        let active = selected == tab;
        if narrow {
            tabs = tabs.child(
                controls::chip(
                    p,
                    format!("prefs-tab/{tab:?}"),
                    title,
                    active,
                    true,
                    move |s: &mut State| s.ui.prefs = tab,
                )
                .px(4.)
                .w((crate::ui::room() + 6.) / if crate::ui::room() < 284. { 2. } else { 3. } - 6.)
                .center(),
            );
            continue;
        }
        if tab == PrefsTab::Backups {
            tabs = tabs.child(caption("DATA"));
        }
        tabs = tabs.child(
            row()
                .key(format!("prefs-tab/{tab:?}"))
                .role("tab")
                .label(title)
                .focusable(true)
                .w_full()
                .h(44.0)
                .pl(12.0)
                .items_center()
                .radius(4.0)
                .fill(if active { p.well } else { p.well.alpha(0.0) })
                .hover_fill(p.well)
                .on_press(move |s: &mut State| s.ui.prefs = tab)
                .gap(10.0)
                .child(el().size(22.0, 22.0).shape(
                    rune::Shape::new()
                        .stroke_svg(
                            match tab {
                                PrefsTab::Keys => {
                                    "M3 6h18v12H3zM6.5 10h1M10 10h1M13.5 10h1M17 10h.5M7 14h10"
                                }
                                PrefsTab::Lighting => {
                                    "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v3M12 19v3M2 12h3M19 12h3"
                                }
                                PrefsTab::Radio => "M2 8Q12 0 22 8M5 12Q12 6 19 12M8 16Q12 12 16 16M12 20h.1",
                                PrefsTab::Battery => "M3 8h15v8H3zM18 10.5h3v3h-3M6 11v2M9 11v2",
                                PrefsTab::Mouse => "M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0zM12 6v4",
                                PrefsTab::Backups => "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6",
                            },
                            1.5,
                            rune::LineCap::Round,
                            if active { p.text } else { p.soft },
                        )
                        .view_box(24.0, 24.0),
                ))
                .child(
                    text(title)
                        .font(theme::STRONG)
                        .color(if active { p.text } else { p.soft }),
                )
                .child(el().grow(1.0))
                .child(el().w(3.0).h(24.0).radius(2.0).gradient(
                    if active { p.pink } else { p.pink.alpha(0.0) },
                    if active {
                        p.violet
                    } else {
                        p.violet.alpha(0.0)
                    },
                )),
        );
    }
    let content = match selected {
        PrefsTab::Keys => col()
            .gap(16.0)
            .child(layers(p, kb))
            .child(sections(
                p,
                kb,
                &[
                    Section::TapHold,
                    Section::AutoShift,
                    Section::Chords,
                    Section::CapsWord,
                ],
            ))
            .child(scanning(p, kb))
            .children(other(p, kb)),
        PrefsTab::Mouse => sections(p, kb, &[Section::Mouse]),
        PrefsTab::Lighting => {
            col()
                .gap(16.0)
                .child(lighting(p, kb))
                .child(sections(p, kb, &[Section::Lighting]))
        }
        PrefsTab::Battery => {
            col()
                .gap(16.)
                .child(battery(p, kb))
                .children(section(p, kb, Section::Battery))
        }
        PrefsTab::Radio => sections(p, kb, &[Section::Radio]),
        PrefsTab::Backups => backups(p),
    };
    let card = col()
        .key(format!("prefs/{selected:?}"))
        .w_full()
        .items_center()
        .py(12.0)
        .radius(theme::CARD_RADIUS)
        .fill(p.card)
        .child(if narrow {
            col().w(crate::ui::room()).child(content)
        } else {
            el().max_w(680.0).w_full().child(content.w_full())
        });
    col().grow(1.0).min_h(0.0).gap(16.0).child(if narrow {
        col()
            .grow(1.)
            .min_h(0.)
            .gap(12.)
            .child(tabs)
            .child(body(p, card))
    } else {
        row()
            .grow(1.0)
            .min_h(0.0)
            .gap(16.0)
            .child(
                col()
                    .w(256.)
                    .min_h(0.)
                    .scroll(rune::ScrollSpec::default())
                    .child(tabs),
            )
            .child(body(p, card).shrink())
    })
}
