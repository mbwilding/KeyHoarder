//! Settings: every scalar the firmware reports, grouped and labelled.

use super::devices::battery_cards;
use super::layout::layer_chips;
use crate::app::{Keyboard, PrefsTab, State};
use crate::model::settings::{self, Control, Section, Setting};
use crate::ui::components::controls::Scroll;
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
        Control::Stored => return None,
        Control::Toggle => (
            String::new(),
            row().justify_end().child(controls::switch(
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
    if !kb.supports_setting(setting.name) {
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
        (Control::Toggle, _) => row()
            .w_full()
            .items_center()
            .gap(12.)
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .gap(4.)
                    .child(text(setting.label).font(theme::STRONG).color(p.text))
                    .child(surface::note(p, setting.hint)),
            )
            .child(control),
        _ => surface::setting_row(p, setting.label, setting.hint, &value, control),
    })
}

fn section(p: &Palette, kb: &Keyboard, section: Section) -> Option<El> {
    let features = kb.features();
    let mut rows = col().gap(10.);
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
    any.then(|| surface::card(p, section.title(), rows).key(format!("section/{section:?}")))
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
    use keyboard_lighting::Effect;
    use rune::Color;
    let columns = if crate::ui::room() < 316. { 2 } else { 3 };
    let effects = controls::grid(EFFECTS.len(), columns, |i| {
        let mode = i as u8;
        let selected = kb.mode == mode;
        let stroke = |path: &str| controls::line_icon(p, path, selected);
        let (name, icon) = match Effect::standard(mode, 0) {
            Effect::Layer(_) => (
                "Layer colours",
                stroke("M12 3 2 8l10 5 10-5zM2 12l10 5 10-5M2 16l10 5 10-5"),
            ),
            Effect::Rainbow { wave: true } => (
                EFFECTS[i],
                stroke("M2 11Q7 2 12 11T22 11M2 17Q7 8 12 17T22 17"),
            ),
            Effect::Rainbow { wave: false } => (
                EFFECTS[i],
                stroke("M2 17a10 10 0 0 1 20 0M6 17a6 6 0 0 1 12 0M10 17a2 2 0 0 1 4 0"),
            ),
            Effect::Stalker(_) => ("Key trail", stroke("M2 12h4l3-8 5 16 3-8h5")),
            Effect::Solid([r, g, b, w]) => (
                EFFECTS[i],
                el().size(18., 18.).center().child(
                    el().size(13., 13.)
                        .radius(7.)
                        .border(1., p.faint)
                        .fill(Color::srgb_u8(r.max(w), g.max(w), b.max(w))),
                ),
            ),
            Effect::Off => (EFFECTS[i], stroke("M12 2v10M7 5a9 9 0 1 0 10 0")),
        };
        controls::tile(
            p,
            format!("led-mode/{i}"),
            name,
            icon,
            selected,
            true,
            move |s| s.set_mode(mode),
        )
    });
    let mut body = col().gap(10.).child(effects);
    for mut setting in settings::SETTINGS
        .iter()
        .copied()
        .filter(|s| s.section == Section::Lighting)
    {
        if setting.name == "led.fade" && kb.scalar("led.speed").is_none() {
            setting.control = Control::Toggle;
            setting.hint = "Fade in the new layer when switching layers.";
        }
        if let Some(line) = setting_row(p, kb, &setting) {
            body = body.child(line);
        }
    }
    surface::card(p, "Lighting effect", body)
}

fn battery(p: &Palette, kb: &Keyboard) -> El {
    let status = match kb.battery_sides() {
        Some(sides) => battery_cards(p, sides),
        None => surface::note(p, "No reading yet."),
    };
    surface::card(p, "Battery level", status)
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
    let save = controls::button(p, "backup-save", "Save a backup", true, true)
        .on_press(State::save_backup);
    let restore = controls::button(p, "backup-restore", "Restore a backup", true, false)
        .on_press(State::open_backup);
    let card = |title: &str, description: &str, action: El| {
        surface::card(
            p,
            title,
            col()
                .gap(14.)
                .child(surface::note(p, description))
                .child(row().child(action)),
        )
    };
    col().gap(14.)
        .child(card("Save a backup", "Export the layout, macros, colours and settings to a TOML file. This includes unsaved edits.", save))
        .child(card("Restore a backup", "Choose a TOML backup for this model. Restoring replaces your current edits immediately. Select Save changes to keep them after a restart.", restore))
}

pub fn view(s: &State, p: &Palette, height: f32) -> El {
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
            .w_full()
            .gap(4.)
            .padding(14.)
            .radius(theme::CARD_RADIUS)
            .fill(p.card)
            .border(1., p.line)
    };
    if !narrow {
        if let Some(layout) = kb.layout
            && height >= 660.
        {
            tabs = tabs
                .child(el().w_full().center().pb(10.).child(keyboard::thumbnail(
                    p,
                    layout,
                    [190., 72.],
                    Some(kb),
                )))
                .child(text(layout.name).font(theme::HEADING).color(p.text))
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
        tabs = tabs.child(caption("Keyboard settings"));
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
        let icon = el().size(22.0, 22.0).shape(
            rune::Shape::new()
                .stroke_svg(
                    match tab {
                        PrefsTab::Keys => {
                            "M3 6h18v12H3zM6.5 10h1M10 10h1M13.5 10h1M17 10h.5M7 14h10"
                        }
                        PrefsTab::Lighting => {
                            "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v3M12 19v3M2 12h3M19 12h3"
                        }
                        PrefsTab::Radio => {
                            "M2 8Q12 0 22 8M5 12Q12 6 19 12M8 16Q12 12 16 16M12 20h.1"
                        }
                        PrefsTab::Battery => "M3 8h15v8H3zM18 10.5h3v3h-3M6 11v2M9 11v2",
                        PrefsTab::Mouse => "M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0zM12 6v4",
                        PrefsTab::Backups => "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6",
                    },
                    1.5,
                    rune::LineCap::Round,
                    if active { p.accent_soft } else { p.soft },
                )
                .view_box(24.0, 24.0),
        );
        tabs = tabs.child(
            controls::tab(p, format!("prefs-tab/{tab:?}"), title, active, icon)
                .w_full()
                .h(40.)
                .on_press(move |s: &mut State| s.ui.prefs = tab)
                .gap(10.0),
        );
    }
    tabs = if narrow {
        col().gap(8.).child(tabs).child(
            row()
                .items_center()
                .justify_between()
                .child(surface::heading(p, "Theme"))
                .child(controls::appearance(s, p)),
        )
    } else {
        tabs.child(caption("Theme"))
            .child(controls::appearance(s, p))
    };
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
            .children(other(p, kb)),
        PrefsTab::Mouse => sections(p, kb, &[Section::Mouse]),
        PrefsTab::Lighting => {
            let mut list = col().gap(12.).child(lighting(p, kb));
            let wired = section(p, kb, Section::Wired);
            let wireless = section(p, kb, Section::Wireless);
            match (wired, wireless) {
                (Some(left), Some(right)) if crate::ui::room() >= 890. => {
                    list = list.child(
                        row()
                            .w_full()
                            .gap(14.)
                            .child(left.flex_basis(0.).grow(1.))
                            .child(right.flex_basis(0.).grow(1.)),
                    );
                }
                (left, right) => list = list.children(left).children(right),
            }
            list
        }
        PrefsTab::Battery => {
            col()
                .gap(16.)
                .child(battery(p, kb))
                .children(section(p, kb, Section::Battery))
        }
        PrefsTab::Radio => sections(p, kb, &[Section::Radio])
            .child(surface::note(p, "The firmware stores transmit power and channel hopping for future RF support. These settings currently have no effect on the radio or Bluetooth.")),
        PrefsTab::Backups => backups(p),
    };
    let card = content.key(format!("prefs/{selected:?}")).w_full();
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
            .child(col().w(256.).min_h(0.).child(tabs).vertical(p))
            .child(body(p, card).shrink())
    })
}
