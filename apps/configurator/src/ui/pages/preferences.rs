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

fn control(p: &Palette, kb: &Keyboard, name: &str, shown: &Control) -> Option<(String, El)> {
    let (index, scalar) = kb.scalar(name)?;
    let range = (scalar.min, scalar.max);
    let value = scalar.value;
    let shown = *shown;
    let display = settings::display(&shown, value);
    Some(match shown {
        Control::Toggle => (
            String::new(),
            row().grow(1.0).child(controls::switch(
                p,
                format!("setting/{name}"),
                name,
                value != 0,
                move |s: &mut State| s.set_scalar(index, u16::from(value == 0)),
            )),
        ),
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
            display,
            controls::slider(
                p,
                format!("setting/{name}"),
                name,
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
    let (value, control) = control(p, kb, setting.name, &setting.control)?;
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
            "Wireless lights stay on when idle. Set an idle timeout in LED settings for automatic sleep.".into()
        } else {
            let time = settings::display(&setting.control, idle.value);
            format!(
                "Wireless lights turn off after {time} of inactivity. Change this in LED settings."
            )
        };
        rows = rows.child(surface::note(p, note).key("sleep-summary"));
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
            ),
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
            "Per key colors are kept as stored on the keyboard and are not edited here.",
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

fn advanced(p: &Palette, kb: &Keyboard) -> El {
    let mut rows = col().gap(16.0);
    let interval = kb.keyscan;
    rows = rows.child(surface::setting_row(
        p,
        "Key scan interval",
        "How often the keyboard scans its keys. Lower is faster and uses more power.",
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
    for scalar in &kb.scalars {
        if settings::find(&scalar.name).is_some() {
            continue;
        }
        let shown = settings::generic(scalar.min, scalar.max);
        if let Some((value, control)) = control(p, kb, &scalar.name, &shown) {
            rows = rows.child(surface::setting_row(
                p,
                &scalar.name,
                &format!("{} to {}", scalar.min, scalar.max),
                &value,
                control,
            ));
        }
    }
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
            "A backup holds every setting, including the stored colors. Restoring applies it live; save to keep it.",
        ))
        .child(
            row()
                .gap(10.0)
                .child(button("backup-save", "Save a backup", State::save_backup))
                .child(button("backup-restore", "Restore a backup", State::open_backup)),
        );
    col()
        .gap(16.0)
        .child(surface::card(p, "Advanced", rows))
        .child(surface::card(p, "Backup", backup))
}

pub fn view(s: &State, p: &Palette) -> El {
    let Some(kb) = s.ready() else { return el() };
    let features = kb.features();
    let power = kb.has_battery() || kb.has_radio();
    let selected = match s.ui.prefs {
        PrefsTab::Wireless if !power => PrefsTab::Keys,
        PrefsTab::Lighting if !features.lighting => PrefsTab::Keys,
        tab => tab,
    };
    let caption = |line: &str| {
        col()
            .w_full()
            .gap(8.0)
            .pt(14.0)
            .child(text(line.to_owned()).font(theme::SMALL).color(p.muted))
            .child(el().w_full().h(1.0).fill(p.line))
    };
    let narrow = crate::ui::narrow();
    let tab_width = if narrow { crate::ui::room() } else { 256.0 };
    let mut tabs = col()
        .w(tab_width)
        .gap(4.0)
        .padding(20.0)
        .radius(theme::CARD_RADIUS)
        .linear_gradient(200.0, [(0.0, p.glow), (0.55, p.card)]);
    if let Some(layout) = kb.layout {
        tabs = tabs
            .child(el().w_full().center().pb(10.0).child(keyboard::thumbnail(
                p,
                layout,
                [(tab_width - 40.0).max(1.0), 120.],
                Some(kb),
            )))
            .child(text(layout.name).font(theme::BIG).color(p.text));
    }
    tabs = tabs
        .child(
            text(format!("{} / {}", kb.device.vendor, kb.device.model))
                .font(theme::HEADING)
                .color(p.soft),
        )
        .child(caption("DEVICE SETTINGS"));
    for (tab, title) in [
        (PrefsTab::Keys, "Keys and Layers"),
        (PrefsTab::Lighting, "LED"),
        (
            PrefsTab::Wireless,
            if kb.has_battery() {
                "Battery"
            } else {
                "Wireless"
            },
        ),
        (PrefsTab::Advanced, "Backups"),
    ] {
        let offered = match tab {
            PrefsTab::Lighting => features.lighting,
            PrefsTab::Wireless => power,
            _ => true,
        };
        if !offered {
            continue;
        }
        if tab == PrefsTab::Advanced {
            tabs = tabs.child(caption("GLOBAL SETTINGS"));
        }
        let active = selected == tab;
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
                                PrefsTab::Wireless if !kb.has_battery() => "M2 8Q12 0 22 8M5 12Q12 6 19 12M8 16Q12 12 16 16M12 20h.1",
                                PrefsTab::Wireless => "M3 8h15v8H3zM18 10.5h3v3h-3M6 11v2M9 11v2",
                                PrefsTab::Advanced => "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6",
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
        PrefsTab::Keys => col().gap(16.0).child(layers(p, kb)).child(sections(
            p,
            kb,
            &[
                Section::TapHold,
                Section::AutoShift,
                Section::Chords,
                Section::CapsWord,
                Section::Mouse,
            ],
        )),
        PrefsTab::Lighting => {
            col()
                .gap(16.0)
                .child(lighting(p, kb))
                .child(sections(p, kb, &[Section::Lighting]))
        }
        PrefsTab::Wireless => {
            let mut panel = col().gap(16.0);
            if kb.has_battery() {
                panel = panel
                    .child(battery(p, kb))
                    .children(section(p, kb, Section::Battery));
            }
            if kb.has_radio() {
                panel = panel.children(section(p, kb, Section::Radio));
            }
            panel
        }
        PrefsTab::Advanced => advanced(p, kb),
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
        body(p, col().gap(16.0).child(tabs).child(card))
    } else {
        row()
            .grow(1.0)
            .min_h(0.0)
            .gap(16.0)
            .child(tabs)
            .child(body(p, card).shrink())
    })
}
