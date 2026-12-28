//! Settings: every scalar the firmware reports, grouped and labelled.

use super::layout::layer_chips;
use crate::app::{Dialog, Keyboard, PrefsTab, State};
use crate::model::settings::{self, Control, Section, Setting};
use crate::ui::components::battery;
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
                move |s: &mut State, f, fine| {
                    let mut control = shown;
                    if fine && let Control::Slider { step, .. } = &mut control {
                        *step = 1;
                    }
                    s.set_setting(field, settings::at(&control, range, f));
                },
                move |s: &mut State, by, fine| {
                    let increment = if fine { 1 } else { i32::from(step.max(1)) };
                    let next = i32::from(value) + by * increment;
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
            .child(surface::setting_name(p, setting.label, setting.hint, p.text).grow(1.))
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
        && features.wireless
        && kb.settings.power.sleep_enabled
    {
        let idle = kb.settings.lighting.wireless.idle_timeout_s;
        let note = if idle == 0 {
            tr!("preferences.wireless_lights_stay_on_when_idle_set").into()
        } else {
            let time = settings::display(&settings::setting(Field::WirelessIdle).control, idle);
            tr!(
                "preferences.wireless_lights_turn_off_after_time_of",
                time = time
            )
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
        tr!("picker.layers"),
        col().gap(16.0).child(surface::setting_row(
            p,
            tr!("preferences.default_layer"),
            tr!("preferences.the_layer_the_keyboard_starts_on"),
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
    let names: [&str; EFFECTS.len()] = [
        tr!("preferences.layer_colors"),
        tr!("preferences.rainbow_wave"),
        tr!("preferences.rainbow"),
        tr!("preferences.key_trail"),
        tr!("preferences.red"),
        tr!("preferences.green"),
        tr!("preferences.blue"),
        tr!("preferences.white"),
        tr!("overlay.off"),
    ];
    let modes = (0..EFFECTS.len()).filter(|&i| kb.supports_effect(i as u8));
    let effects = controls::tile_grid(modes.map(|i| {
        let mode = i as u8;
        let selected = kb.mode == mode;
        let stroke = |path: &str| controls::line_icon(p, path, selected);
        let (name, icon) = match Effect::standard(mode, 0) {
            Effect::Layer(_) => (
                tr!("preferences.layer_colors"),
                stroke("M12 3 2 8l10 5 10-5zM2 12l10 5 10-5M2 16l10 5 10-5"),
            ),
            Effect::Rainbow { wave: true } => (
                names[i],
                stroke("M2 11Q7 2 12 11T22 11M2 17Q7 8 12 17T22 17"),
            ),
            Effect::Rainbow { wave: false } => (
                names[i],
                stroke("M2 17a10 10 0 0 1 20 0M6 17a6 6 0 0 1 12 0M10 17a2 2 0 0 1 4 0"),
            ),
            Effect::Stalker(_) => (
                tr!("preferences.key_trail"),
                stroke("M2 12h4l3-8 5 16 3-8h5"),
            ),
            Effect::Solid([r, g, b, w]) => (
                names[i],
                el().size(18., 18.).center().child(
                    el().size(13., 13.)
                        .radius(7.)
                        .border(1., p.faint)
                        .fill(Color::srgb_u8(r.max(w), g.max(w), b.max(w))),
                ),
            ),
            Effect::Off => (names[i], stroke("M12 2v10M7 5a9 9 0 1 0 10 0")),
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
    surface::card(p, tr!("preferences.lighting_effect"), body)
}

fn battery(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let status = match kb.battery_sides() {
        Some(sides) => battery::cards(p, s, sides),
        None => surface::note(p, tr!("preferences.no_reading_yet")),
    };
    surface::card(p, tr!("picker.battery_level"), status)
}

fn backups(s: &State, p: &Palette) -> El {
    let save = controls::button(
        p,
        "backup-save",
        tr!("preferences.save_a_backup"),
        true,
        true,
    )
    .on_press(State::save_backup);
    let restore = controls::button(
        p,
        "backup-restore",
        tr!("preferences.restore_a_backup"),
        true,
        false,
    )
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
    col()
        .gap(14.)
        .child(card(
            tr!("preferences.save_a_backup"),
            tr!("preferences.export_the_layout_macros_colors_and_settings"),
            save,
        ))
        .child(card(
            tr!("preferences.restore_a_backup"),
            if s.supports_flash() {
                tr!("preferences.choose_a_keyhoarder_toml_or_a_bazecor")
            } else {
                tr!("preferences.choose_a_toml_backup_for_this_model")
            },
            restore,
        ))
        .children(s.factory_board().map(|board| {
            let description = if board.features.lighting {
                tr!("preferences.reset_all_layers_keys_colors_macros_chords")
            } else {
                tr!("preferences.reset_all_layers_keys_macros_chords_and")
            };
            card(
                tr!("preferences.factory_defaults"),
                description,
                controls::outline(
                    p,
                    "backup-defaults",
                    tr!("preferences.restore_defaults"),
                    !s.saving && !s.discarding,
                    |s| s.open_dialog(Dialog::RestoreDefaults),
                ),
            )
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
        tr!("preferences.restore_defaults"),
        !s.saving && !s.discarding && s.factory_board().is_some(),
        State::restore_defaults,
    );
    surface::dialog(
        p,
        height,
        &tr!(
            "preferences.reset_s_session_name",
            s_session_name = s.session_name()
        ),
        col()
            .gap(14.)
            .child(surface::note(
                p,
                tr!("preferences.this_replaces_every_layer_and_all_keyboard"),
            ))
            .child(surface::note(
                p,
                tr!("preferences.review_the_defaults_in_the_editor_choose"),
            ))
            .child(
                row()
                    .justify_end()
                    .gap(8.)
                    .flex_wrap()
                    .child(cancel)
                    .child(confirm),
            ),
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
        (PrefsTab::Keys, tr!("manager.keyboard"), true),
        (PrefsTab::Mouse, Section::Mouse.title(), features.mouse),
        (
            PrefsTab::Lighting,
            tr!("settings.lighting"),
            features.lighting,
        ),
        (PrefsTab::Battery, tr!("settings.battery"), kb.has_battery()),
        (PrefsTab::Backups, tr!("preferences.backups"), true),
    ];
    let selected = options
        .iter()
        .find(|&&(tab, _, enabled)| enabled && tab == s.ui.prefs)
        .map_or(PrefsTab::Keys, |item| item.0);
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
                .child(text(layout.display_name).font(theme::HEADING).color(p.text))
                .children(layout.experimental.then(|| controls::experimental(p)))
                .child(
                    text(tr!(
                        "preferences.count_keys_kb_layers_layers",
                        count = layout.keys.len(),
                        kb_layers = kb.layers()
                    ))
                    .font(theme::SMALL)
                    .color(p.soft),
                );
        }
        tabs = tabs.child(
            col()
                .w_full()
                .gap(8.0)
                .pt(14.0)
                .child(
                    text(tr!("preferences.keyboard_settings"))
                        .font(theme::SMALL)
                        .color(p.muted),
                )
                .child(el().w_full().h(1.0).fill(p.line)),
        );
    }
    for (tab, title, offered) in options {
        if !offered {
            continue;
        }
        let active = selected == tab;
        let icon = match tab {
            PrefsTab::Keys => Icon::Keyboard,
            PrefsTab::Lighting => Icon::Lighting,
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
        tabs = tabs.child(button.on_press(move |s: &mut State| {
            s.ui.prefs = tab;
            if tab == PrefsTab::Battery {
                s.refresh_links();
            }
        }));
    }
    let content = match selected {
        PrefsTab::Keys => col().gap(16.0).child(layers(p, kb)).child(sections(
            p,
            kb,
            &[
                Section::TapHold,
                Section::Chords,
                Section::AutoShift,
                Section::CapsWord,
            ],
        )),
        PrefsTab::Mouse => sections(p, kb, &[Section::Mouse]),
        PrefsTab::Lighting => {
            let mut list = col().gap(12.).child(lighting(p, kb));
            let wired = section(p, kb, Section::Wired);
            let wireless = section(p, kb, Section::Wireless);
            match (wired, wireless) {
                (Some(left), Some(right))
                    if crate::ui::room() >= if narrow { 640. } else { 890. } =>
                {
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
                .child(battery(s, p, kb))
                .children(section(p, kb, Section::Battery))
        }
        PrefsTab::Backups => backups(s, p),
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
