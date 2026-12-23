//! Settings: every scalar the firmware reports, grouped and labelled.

use super::devices::battery_cards;
use super::layout::layer_chips;
use crate::app::{Dialog, Keyboard, PrefsTab, State};
use crate::model::settings::{self, Control, Section, Setting};
use crate::ui::components::controls::Scroll;
use crate::ui::components::{Icon, controls, keyboard, surface};
use crate::ui::pages::body;
use crate::ui::theme::{self, Palette};
use keyboard_lighting::EFFECTS;
use keyboard_settings::Field;
use rune::{El, col, el, row, text};

fn control(
    p: &Palette,
    kb: &Keyboard,
    field: Field,
    label: &str,
    shown: &Control,
) -> Option<(String, El)> {
    let name = field.name();
    let range = field.range();
    let value = field.get(&kb.settings);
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
                move |s: &mut State| s.set_setting(field, u16::from(value == 0)),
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
                    move |s: &mut State| s.set_setting(field, i as u16),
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
                move |s: &mut State, f| s.set_setting(field, settings::at(&shown, range, f)),
                move |s: &mut State, by| {
                    let next = i32::from(value) + by * i32::from(step.max(1));
                    let lo = i32::from(min.max(range.0));
                    let hi = i32::from(max.min(range.1)).max(lo);
                    s.set_setting(field, next.clamp(lo, hi) as u16);
                },
            ),
        ),
    })
}

fn setting_row(p: &Palette, kb: &Keyboard, setting: &Setting) -> Option<El> {
    let field = setting.field;
    if !kb.supports_setting(field)
        || (field == Field::SleepDelay && !kb.settings.power.sleep_enabled)
    {
        return None;
    }
    let (value, control) = control(p, kb, field, setting.label, &setting.control)?;
    Some(match setting.control {
        shown @ Control::Slider { min, max, .. } => surface::slider_row(
            p,
            setting.label,
            setting.hint,
            &value,
            (
                &settings::display(&shown, min),
                &settings::display(&shown, max),
            ),
            control,
        ),
        Control::Toggle => row()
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
    for setting in settings::ORDER
        .iter()
        .copied()
        .map(settings::setting)
        .filter(|s| s.section == section)
    {
        if let Some(line) = setting_row(p, kb, &setting) {
            rows = rows.child(line);
            any = true;
        }
    }
    if section == Section::Battery
        && features.lighting
        && kb.has_radio()
        && kb.settings.power.sleep_enabled
    {
        let idle = kb.settings.lighting.wireless.idle_timeout_s;
        let note = if idle == 0 {
            "Wireless lights stay on when idle. Set an idle timeout in Lighting for automatic sleep.".into()
        } else {
            let time = settings::display(&settings::setting(Field::WirelessIdle).control, idle);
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
            ),
        )),
    )
}

fn lighting(p: &Palette, kb: &Keyboard) -> El {
    use keyboard_lighting::Effect;
    use rune::Color;
    let modes = (0..EFFECTS.len()).filter(|&i| kb.supports_effect(i as u8));
    let effects = controls::tile_grid(modes.map(|i| {
        let mode = i as u8;
        let selected = kb.mode == mode;
        let stroke = |path: &str| controls::line_icon(p, path, selected);
        let (name, icon) = match Effect::standard(mode, 0) {
            Effect::Layer(_) => (
                "Layer colors",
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
    }));
    let mut body = col().gap(10.).child(effects);
    for setting in settings::ORDER
        .iter()
        .copied()
        .map(settings::setting)
        .filter(|s| s.section == Section::Lighting)
    {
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

fn backups(s: &State, p: &Palette) -> El {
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
        .child(card("Save a backup", "Export the layout, macros, colors and settings to a TOML file. This includes unsaved edits.", save))
        .child(card("Restore a backup", if s.supports_flash() {
            "Choose a KeyHoarder TOML or a Bazecor JSON backup for this keyboard. Restoring replaces live edits. Review the layout, then select Save changes to keep it."
        } else {
            "Choose a TOML backup for this model. Restoring replaces your current edits immediately. Select Save changes to keep them after a restart."
        }, restore))
        .children(s.factory_board().map(|board| {
            let description = if board.features.lighting {
                "Reset all layers, keys, colors, macros, chords and keyboard settings."
            } else {
                "Reset all layers, keys, macros, chords and keyboard settings."
            };
            card("Factory defaults", description, controls::outline(
                p, "backup-defaults", "Restore defaults", !s.saving && !s.discarding,
                |s| s.open_dialog(Dialog::RestoreDefaults),
            ))
        }))
}

pub(super) fn defaults_dialog(
    s: &State,
    p: &Palette,
    height: f32,
    cancel: El,
    close: fn(&mut State),
) -> El {
    let confirm = controls::danger(
        p,
        "defaults-confirm".into(),
        "Restore defaults",
        !s.saving && !s.discarding && s.factory_board().is_some(),
        State::restore_defaults,
    );
    surface::dialog(
        p, height, &format!("Reset {}?", s.session_name()),
        col().gap(14.)
            .child(surface::note(p, "This replaces every layer and all keyboard settings, including custom macros, chords and unsaved edits."))
            .child(surface::note(p, "Review the defaults in the editor. Choose Save changes to keep them or Discard to return to your saved setup."))
            .child(row().justify_end().gap(8.).flex_wrap().child(cancel).child(confirm)),
        close,
    )
}

pub fn view(s: &State, p: &Palette, height: f32) -> El {
    const SIDEBAR_WIDTH: f32 = 256.;
    const SIDEBAR_PADDING: f32 = 14.;
    let Some(kb) = s.ready() else { return el() };
    let features = kb.features();
    let narrow = crate::ui::narrow() || height < 510.;
    let options = [
        (PrefsTab::Keys, "Keyboard", true),
        (
            PrefsTab::Mouse,
            if narrow { "Mouse" } else { "Mouse keys" },
            features.mouse,
        ),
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
    let count = options.iter().filter(|item| item.2).count();
    let columns = if crate::ui::room() >= 104. * count as f32 {
        count
    } else {
        count.div_ceil(2)
    };
    let mut tabs = if narrow {
        el().w_full().equal_columns(columns).gap(6.)
    } else {
        p.sidebar_card(col())
            .w_full()
            .gap(4.)
            .padding(SIDEBAR_PADDING)
            .radius(theme::CARD_RADIUS)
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
        let icon = match tab {
            PrefsTab::Keys => Icon::Keyboard,
            PrefsTab::Lighting => Icon::Lighting,
            PrefsTab::Radio => Icon::Wireless,
            PrefsTab::Battery => Icon::Battery,
            PrefsTab::Mouse => Icon::Mouse,
            PrefsTab::Backups => Icon::Save,
        };
        let key = format!("prefs-tab/{tab:?}");
        let button = if narrow {
            controls::compact_tab(
                p,
                key,
                title,
                title,
                icon,
                active,
                crate::ui::room() / columns as f32,
            )
        } else {
            controls::tab(p, key, title, active, icon)
                .w_full()
                .h(40.)
                .gap(10.)
        };
        tabs = tabs.child(button.on_press(move |s: &mut State| s.ui.prefs = tab));
    }
    tabs = if narrow {
        let width = (crate::ui::room() - 56.).max(1.);
        col().gap(8.).child(tabs).child(
            row()
                .items_center()
                .justify_between()
                .child(surface::heading(p, "Theme"))
                .child(controls::appearance(s, p, width)),
        )
    } else {
        let width = SIDEBAR_WIDTH - controls::GUTTER - 2. * SIDEBAR_PADDING;
        tabs.child(caption("Theme"))
            .child(controls::appearance(s, p, width))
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
                    Section::Chords,
                    Section::AutoShift,
                    Section::CapsWord,
                ],
            ))
,
        PrefsTab::Mouse => sections(p, kb, &[Section::Mouse]),
        PrefsTab::Lighting => {
            let mut list = col().gap(12.).child(lighting(p, kb));
            let wired = section(p, kb, Section::Wired);
            let wireless = section(p, kb, Section::Wireless);
            match (wired, wireless) {
                (Some(left), Some(right)) if crate::ui::room() >= if narrow { 640. } else { 890. } => {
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
        PrefsTab::Backups => backups(s,p),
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
            .child(col().w(SIDEBAR_WIDTH).min_h(0.).child(tabs).vertical(p))
            .child(body(p, card).shrink())
    })
}
