//! Cards, section headings, dialogs and messages.

use super::{Icon, controls::Scroll};
use crate::app::{State, Tone};
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

pub fn progress_bar(p: &Palette, done: usize, total: usize) -> El {
    let fraction = if total == 0 {
        0.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };
    el().w_full().h(8.0).radius(4.0).fill(p.line).child(
        el().w_frac(fraction).h(8.0).radius(4.0).linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0., p.gradient.start), (1., p.gradient.end)],
        ),
    )
}

pub fn reading(p: &Palette, s: &State) -> El {
    let name = s
        .device
        .as_ref()
        .map(|d| d.name.as_str())
        .or_else(|| s.kb.as_ref()?.layout.map(|layout| layout.display_name))
        .unwrap_or_else(|| tr!("manager.keyboard"));
    let (done, total) = s.read_progress;
    let title = tr!("section.reading_name", name = name);
    let mut header = row()
        .items_center()
        .gap(10.)
        .child(Icon::Keyboard.badge(p, 32.))
        .child(
            text(title.clone())
                .font(theme::STRONG)
                .color(p.text)
                .grow(1.)
                .shrink()
                .wrap(),
        );
    if total > 1 {
        let percent = (done * 100 / total).min(99);
        header = header.child(
            text(format!("{percent}%"))
                .font(theme::STRONG)
                .color(p.accent_soft),
        );
    }
    p.frame(col(), p.line)
        .key(format!("reading/{}", s.id))
        .role("status")
        .label(title)
        .w_full()
        .padding(if crate::ui::narrow() { 14. } else { 20. })
        .gap(14.)
        .radius(12.)
        .fill(p.card)
        .child(header)
        .child(progress_bar(p, done, total).key(format!("read-progress/{}", s.id)))
}

pub fn model_title(p: &Palette, name: &str, badge: Option<El>) -> El {
    let narrow = crate::ui::narrow();
    let label = text(name)
        .font(if narrow { theme::HEADING } else { theme::TITLE })
        .color(p.text)
        .shrink()
        .wrap();
    let Some(badge) = badge else { return label };
    if narrow {
        col().shrink().gap(5.).child(label).child(badge)
    } else {
        row()
            .shrink()
            .items_center()
            .gap(9.)
            .child(label)
            .child(badge.self_center())
    }
}

pub fn keyboard_entry(
    p: &Palette,
    key: &str,
    board: Option<&keyboards::Keyboard>,
    name: &str,
    subtitle: &str,
    button: &str,
    run: impl Fn(&mut State) + 'static,
) -> El {
    let narrow = crate::ui::narrow();
    let mut item = p
        .frame(row(), p.line)
        .key(key)
        .role("button")
        .label(format!("{button} {name}"))
        .focusable(true)
        .w_full()
        .items_center()
        .gap(if narrow { 10. } else { 24. })
        .padding(if narrow { 14. } else { 20. })
        .radius(12.)
        .fill(p.card)
        .hover_fill(p.surface_hover())
        .press_brightness(0.88)
        .press_scale(0.985)
        .on_press(run);
    if crate::ui::room() >= 520.
        && let Some(layout) = board
    {
        item = item.child(
            el().size(
                if narrow { 118. } else { 180. },
                if narrow { 62. } else { 88. },
            )
            .center()
            .radius(8.)
            .fill(p.well)
            .child(super::keyboard::thumbnail(
                p,
                layout,
                if narrow { [106., 52.] } else { [148., 72.] },
                None,
            )),
        );
    }
    item.child(
        col()
            .grow(1.)
            .shrink()
            .gap(6.)
            .child(model_title(
                p,
                name,
                board
                    .filter(|b| b.experimental && !key.starts_with("brand/"))
                    .map(|_| super::controls::experimental(p).key(format!("experimental/{key}"))),
            ))
            .child(text(subtitle).font(theme::BODY).color(p.muted).wrap()),
    )
    .child(if p.dark {
        el().px(14.)
            .h(36.)
            .center()
            .radius(theme::RADIUS)
            .fill(p.accent.alpha(0.2))
            .child(text(button).font(theme::STRONG).color(p.accent_soft))
    } else {
        row()
            .items_center()
            .gap(6.)
            .child(text(button).font(theme::TOOL).color(p.accent_soft))
            .child(
                el().size(16., 16.).shape(
                    rune::Shape::new()
                        .stroke_svg("M6 3l5 5-5 5", 1.6, rune::LineCap::Round, p.accent_soft)
                        .view_box(16., 16.),
                ),
            )
    })
}

pub fn alert(p: &Palette, title: &str, detail: &str) -> El {
    let accent = p.bad;
    row()
        .w_full()
        .gap(12.)
        .padding(14.)
        .radius(theme::CARD_RADIUS)
        .fill(p.card.mix(accent, if p.dark { 0.04 } else { 0.08 }))
        .border(1., p.card.mix(accent, 0.65))
        .child(
            el().size(22., 22.)
                .center()
                .radius(11.)
                .border(2., accent)
                .child(text("!").font(theme::HEADING).color(accent)),
        )
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(5.)
                .child(
                    text(title)
                        .font(theme::HEADING)
                        .color(if p.dark {
                            accent.mix(p.text, 0.18)
                        } else {
                            accent
                        })
                        .wrap(),
                )
                .child(text(detail).font(theme::BODY).color(p.text).wrap().w_full()),
        )
}

pub fn card(p: &Palette, title: &str, body: El) -> El {
    let mut c = p
        .frame(col(), p.line)
        .w_full()
        .padding(14.)
        .gap(12.0)
        .radius(theme::CARD_RADIUS)
        .fill(p.card);
    if !title.is_empty() {
        let mut head = row().gap(10.0).items_center();
        if let Some(icon) = icon(title) {
            head = head.child(icon.badge(p, 28.));
        }
        c = c.child(head.child(text(title).font(theme::HEADING).color(p.soft)));
    }
    c.child(body)
}

fn icon(title: &str) -> Option<Icon> {
    Some(match title {
        v if v == tr!("picker.layers") => Icon::Layers,
        v if v == tr!("settings.tap_and_hold") => Icon::TapHold,
        v if v == tr!("settings.auto_shift") => Icon::Shift,
        v if v == tr!("settings.chords") => Icon::Chords,
        v if v == tr!("settings.caps_word") => Icon::Caps,
        v if v == tr!("settings.mouse") => Icon::Mouse,
        v if v == tr!("settings.lighting") || v == tr!("preferences.lighting_effect") => {
            Icon::Lighting
        }
        v if v == tr!("settings.battery") || v == tr!("picker.battery_level") => Icon::Battery,
        v if v == tr!("settings.wired") => Icon::Wired,
        v if v == tr!("preferences.factory_defaults") => Icon::Reset,
        v if v == tr!("preferences.restore_a_backup") => Icon::Restore,
        v if v == tr!("settings.radio") || v == tr!("settings.wireless") => Icon::Wireless,
        v if v == tr!("devices.general") => Icon::Settings,
        v if v == tr!("devices.startup_and_tray") => Icon::Play,
        v if v == tr!("overlay.overlay_appearance") => Icon::Colors,
        v if v == tr!("preferences.save_a_backup") => Icon::Download,
        v if v == tr!("firmware.installed_firmware") => Icon::Firmware,
        v if v == tr!("firmware.update") => Icon::Restore,
        _ => return None,
    })
}

pub fn heading(p: &Palette, title: &str) -> El {
    text(title).font(theme::SMALL).color(p.muted)
}

pub fn note(p: &Palette, line: impl Into<String>) -> El {
    text(line.into())
        .font(theme::BODY)
        .color(p.muted)
        .wrap()
        .w_full()
}

pub fn callout(p: &Palette, line: impl Into<String>) -> El {
    row()
        .w_full()
        .items_center()
        .gap(10.)
        .px(12.)
        .py(8.)
        .radius(theme::RADIUS)
        .fill(p.accent_soft.alpha(0.07))
        .child(Icon::Info.draw(p.accent_soft, 18.))
        .child(
            text(line.into())
                .font(theme::BODY)
                .color(p.soft)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

/// A message filling the space where content would be.
pub fn empty(p: &Palette, icon: Icon, title: &str, line: &str) -> El {
    col()
        .key("empty")
        .grow(1.0)
        .w_full()
        .center()
        .gap(8.0)
        .padding(40.0)
        .child(icon.badge(p, 40.))
        .child(text(title).font(theme::HEADING).color(p.soft))
        .child(
            text(line)
                .font(theme::BODY)
                .color(p.muted)
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        )
}

pub fn tone_color(p: &Palette, tone: Tone) -> rune::Color {
    match tone {
        Tone::Info => p.accent_soft,
        Tone::Good => p.good,
        Tone::Bad => p.bad,
    }
}

/// A centred dialog over a scrim. Clicking outside dismisses it.
pub fn dialog(p: &Palette, height: f32, title: &str, body: El, dismiss: fn(&mut State)) -> El {
    let compact = crate::ui::room() < 440. || height < 540.;
    let panel = col()
        .padding(if compact { 14. } else { 24. })
        .gap(16.0)
        .child(text(title).font(theme::HEADING).color(p.text).wrap())
        .child(if compact {
            body.shrink().min_h(0.).vertical(p)
        } else {
            body
        });
    modal(p, [440., height], panel, dismiss)
}

pub fn modal(p: &Palette, [width, height]: [f32; 2], panel: El, dismiss: fn(&mut State)) -> El {
    el().key("dialog-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(p.scrim)
        .center()
        .on_press(dismiss)
        .child(
            panel
                .key("dialog")
                .w(crate::ui::room().min(width))
                .max_h(height)
                .radius(theme::CARD_RADIUS)
                .fill(p.card)
                .border(1.0, p.line)
                .modal(true, dismiss)
                .on_press(|_: &mut State| {}),
        )
}

pub fn info(p: &Palette, hint: &str) -> El {
    let message = hint.to_owned();
    el().size(18., 18.)
        .role("button")
        .focusable(true)
        .hover_fill(p.tool_hover)
        .on_press(move |s: &mut State| s.notify(Tone::Info, message.clone()))
        .radius(9.)
        .border(1., p.muted)
        .center()
        .label(hint)
        .help(hint)
        .child(text("i").font(theme::TINY).color(p.muted))
}

pub fn setting_name(p: &Palette, label: &str, hint: &str, ink: rune::Color) -> El {
    row()
        .shrink()
        .gap(8.)
        .items_center()
        .children((!hint.is_empty()).then(|| info(p, hint)))
        .child(text(label).font(theme::STRONG).color(ink).wrap().shrink())
}

pub fn slider_row(
    p: &Palette,
    label: &str,
    hint: &str,
    value: &str,
    ends: (&str, &str),
    control: El,
) -> El {
    let name = setting_name(p, label, hint, p.soft);
    // Fixed widths, so every track in a card starts and ends at the same place.
    let end = |t: &str, right: bool| {
        let label = text(t.to_owned()).font(theme::SMALL).color(p.muted);
        let slot = row()
            .w(if crate::ui::narrow() { 48. } else { 62. })
            .child(label);
        if right { slot.justify_end() } else { slot }
    };
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(name)
                .child(text(value).font(theme::TOOL).color(p.soft)),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(end(ends.0, false))
                .child(control)
                .child(end(ends.1, true)),
        )
}

pub fn setting_row(p: &Palette, label: &str, hint: &str, value: &str, control: El) -> El {
    let label_box = if crate::ui::narrow() {
        col().w_full()
    } else {
        col().w(216.)
    };
    let texts = label_box.child(setting_name(p, label, hint, p.text));
    // On a narrow screen the control sits under its label.
    let mut line = if crate::ui::narrow() {
        col().w_full().gap(10.0)
    } else {
        row().w_full().gap(16.0).items_center()
    }
    .child(texts)
    .child(control);
    if !value.is_empty() {
        line = line.child(
            el().w(72.0)
                .child(text(value).font(theme::STRONG).color(p.accent_soft)),
        );
    }
    line
}
