//! Buttons, chips, switches, sliders and text fields.

use super::Icon;
use crate::app::State;
use crate::ui::theme::{self, Palette};
use rune::{El, Phase, TextEdit, col, el, row, text, text_input};
use rune_kit::{ScrollBar, ScrollBarStyle};

pub fn project_link(p: &Palette, key: &'static str, label: &str, url: impl Into<String>) -> El {
    row()
        .key(key)
        .h(36.)
        .center()
        .radius(theme::RADIUS)
        .fill(p.card)
        .border(1., p.line)
        .hover_brightness(if p.dark { 1.25 } else { 0.94 })
        .press_scale(0.95)
        .press_brightness(0.86)
        .label(label)
        .focusable(true)
        .href(url)
}

fn download_link(s: &State, p: &Palette, key: &'static str, label: &str, icon_only: bool) -> El {
    let (help, url) = s.manager.updates.download();
    let ink = if p.dark { p.accent_soft } else { p.accent };
    project_link(p, key, label, url)
        .description(&help)
        .help(help)
        .px(if icon_only { 9. } else { 10. })
        .gap(6.)
        .child(Icon::Download.draw(ink, 18.))
        .children((!icon_only).then(|| text(label).font(theme::STRONG).color(ink)))
}

#[cfg(target_arch = "wasm32")]
pub fn desktop_download(s: &State, p: &Palette, icon_only: bool) -> El {
    download_link(s, p, "desktop-download", tr!("updates.desktop"), icon_only)
}

pub fn desktop_release(s: &State, p: &Palette, key: &'static str) -> Option<El> {
    #[cfg(target_arch = "wasm32")]
    return Some(download_link(s, p, key, tr!("updates.desktop"), false));
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !firmware_installer::Package::hosted() {
            return None;
        }
        let version = s.manager.updates.available()?;
        Some(
            row()
                .items_center()
                .gap(8.)
                .flex_wrap()
                .child(
                    text(tr!("actions.version_available", version = version))
                        .font(theme::STRONG)
                        .color(p.text),
                )
                .child(download_link(s, p, key, tr!("updates.download"), false)),
        )
    }
}

pub fn overlay_hint(s: &State, p: &Palette) -> El {
    row()
        .key("overlay-requirements")
        .items_center()
        .gap(8.)
        .pl(if crate::ui::room() >= 920. { 64. } else { 0. })
        .flex_wrap()
        .child(
            text(tr!("actions.overlay_needs_the_desktop_app_running_and"))
                .font(theme::SMALL)
                .color(p.soft)
                .wrap()
                .shrink(),
        )
        .child(download_link(
            s,
            p,
            "overlay-download",
            tr!("updates.download"),
            false,
        ))
}

pub fn experimental(p: &Palette) -> El {
    row()
        .self_start()
        .center()
        .px(7.)
        .h(18.)
        .radius(9.)
        .fill(p.warn.alpha(if p.dark { 0.14 } else { 0.10 }))
        .border(1., p.warn.alpha(0.4))
        .label(tr!("actions.experimental"))
        .help(tr!(
            "actions.experimental_support_installation_and_recovery_have_not"
        ))
        .child(
            text(tr!("actions.experimental"))
                .font(theme::TINY)
                .color(p.warn),
        )
}

pub fn badge(p: &Palette, size: f32) -> El {
    row()
        .h(size)
        .min_w(size)
        .center()
        .radius(size / 2.)
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0., p.gradient.start), (1., p.gradient.end)],
        )
        .border(1.5, p.page)
}

pub fn update_badge(p: &Palette, size: f32) -> El {
    let arrow = super::LabelInk::from(p.gradient.ink).icon(
        "M12 20V4M5 11L12 4L19 11",
        [24., 24.],
        size * 0.72,
        Some(3.),
    );
    badge(p, size).child(arrow)
}

pub fn firmware_badge(s: &State, p: &Palette, size: f32) -> Option<(String, El)> {
    if let Some(title) = s.available_update() {
        return Some((title, update_badge(p, size)));
    }
    let kb = s.ready()?;
    let release = kb.scanner_release.as_ref()?;
    if kb.firmware_status != crate::app::FirmwareStatus::Current
        || kb.halves_status() != Some(crate::app::flash::HalvesStatus::Unknown)
        || !kb
            .sides?
            .iter()
            .all(|side| side.link() == Some(config_protocol::Link::Cable))
    {
        return None;
    }
    let check = row()
        .size(size, size)
        .center()
        .radius(size / 2.)
        .fill(p.card)
        .border(1., p.soft)
        .child(text("?").font(theme::STRONG).color(p.soft));
    Some((
        tr!(
            "actions.check_halves_against_firmware_release",
            release = release
        ),
        check,
    ))
}

fn pressable(base: El, key: String, label: &str, enabled: bool) -> El {
    let base = if enabled {
        base.press_scale(0.965).press_brightness(0.87)
    } else {
        base
    };
    base.key(key)
        .role("button")
        .label(label)
        .focusable(enabled)
        .disabled(!enabled)
}

pub fn primary(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let button = button(p, key, label, enabled, true);
    if enabled {
        button.on_press(action)
    } else {
        button
    }
}

pub fn outline(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let button = button(p, key, label, enabled, false);
    if enabled {
        button.on_press(action)
    } else {
        button
    }
}

pub fn danger(
    p: &Palette,
    key: String,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    if !enabled {
        return button(p, key, label, false, false);
    }
    let base = pressable(el(), key, label, true)
        .center()
        .radius(theme::RADIUS)
        .fill(p.card)
        .border(1., p.bad.alpha(0.6))
        .hover_border(p.bad)
        .hover_fill(p.bad.alpha(0.09))
        .press_fill(p.bad.alpha(0.16));
    p.button_label(base, label, p.bad.mix(p.text, 0.24))
        .on_press(action)
}

pub fn button(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    primary: bool,
) -> El {
    let base = pressable(el(), key.into(), label, enabled)
        .center()
        .radius(theme::RADIUS);
    p.button(base, label, enabled, primary)
}

fn theme_icon(choice: theme::Theme, ink: rune::Color) -> El {
    let path = match choice {
        theme::Theme::System => {
            "M4 4H20Q22 4 22 6V16Q22 18 20 18H4Q2 18 2 16V6Q2 4 4 4Z M12 18V21 M8 21H16"
        }
        theme::Theme::Dark => "M21 14A9 9 0 0 1 10 3A8 8 0 0 0 21 14Z",
        theme::Theme::Light => {
            "M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12Z M12 2V4 M12 20V22 M2 12H4 M20 12H22 M5 5L6.4 6.4 M17.6 17.6L19 19 M5 19L6.4 17.6 M17.6 6.4L19 5"
        }
    };
    el().size(17., 17.).shape(
        rune::Shape::new()
            .stroke_svg(path, 1.8, rune::LineCap::Round, ink)
            .view_box(24., 24.),
    )
}

pub fn appearance(s: &State, p: &Palette, width: f32) -> El {
    let current = s.manager.appearance;
    let trigger = pressable(row(), "appearance".into(), tr!("actions.theme"), true)
        .w(width)
        .h(36.)
        .px(9.)
        .gap(7.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.well)
        .border(1., if s.ui.theme_menu { p.accent } else { p.line })
        .hover_fill(p.tool_hover)
        .child(theme_icon(current, p.accent_soft))
        .child(
            el().grow(1.).shrink().child(
                text(current.label())
                    .font(theme::SMALL)
                    .color(p.text)
                    .truncate(),
            ),
        )
        .child(super::select::chevrons(p))
        .on_press(|s: &mut State| s.ui.theme_menu = !s.ui.theme_menu);
    let menu = s.ui.theme_menu.then(|| {
        let mut list = col()
            .key("theme-list")
            .w(width)
            .gap(2.)
            .padding(6.)
            .radius(8.)
            .fill(p.raised)
            .border(1., p.line)
            .anchored("appearance", rune::Side::Bottom, rune::Align::Start, 5.);
        for choice in theme::Theme::ALL {
            let active = current == choice;
            list = list.child(
                row()
                    .key(format!("appearance/{choice:?}"))
                    .role("option")
                    .label(choice.label())
                    .focusable(true)
                    .checked(active)
                    .px(8.)
                    .h(32.)
                    .w_full()
                    .gap(9.)
                    .items_center()
                    .radius(5.)
                    .fill(if active { p.selected } else { p.raised })
                    .hover_fill(p.option_hover(active))
                    .press_brightness(0.87)
                    .child(theme_icon(
                        choice,
                        if active { p.on_selected } else { p.soft },
                    ))
                    .child(
                        el().grow(1.).shrink().child(
                            text(choice.label())
                                .font(theme::TOOL)
                                .color(if active { p.on_selected } else { p.text })
                                .truncate(),
                        ),
                    )
                    .children(active.then(|| {
                        el().size(16., 16.).shape(
                            rune::Shape::new()
                                .stroke_svg(
                                    "M3 8.5 6.5 12 13 4.5",
                                    1.6,
                                    rune::LineCap::Round,
                                    p.on_selected,
                                )
                                .view_box(16., 16.),
                        )
                    }))
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| s.set_appearance(choice, tx)),
            );
        }
        list
    });
    super::select::dropdown(trigger, menu, |s| s.ui.theme_menu = false)
}

pub fn compact_tab(
    p: &Palette,
    key: String,
    title: &str,
    short: &str,
    icon: Icon,
    active: bool,
    width: f32,
) -> El {
    let stacked = width < 98.;
    let base = if stacked {
        col().gap(2.).h(46.)
    } else {
        row().gap(5.).h(42.)
    };
    base.key(key)
        .role("tab")
        .press_scale(0.965)
        .press_brightness(0.87)
        .label(title)
        .focusable(true)
        .checked(active)
        .min_w(0.)
        .center()
        .radius(theme::RADIUS)
        .fill(if active { p.selected } else { p.chip })
        .hover_fill(p.option_hover(active))
        .child(icon.draw(if active { p.on_selected } else { icon.ink(p) }, 18.))
        .child(
            text(short)
                .font(if width < 70. {
                    theme::TINY
                } else {
                    theme::SMALL
                })
                .color(if active { p.on_selected } else { p.soft }),
        )
}

pub fn tab(p: &Palette, key: String, title: &str, active: bool, icon: Icon) -> El {
    row()
        .key(key)
        .role("tab")
        .press_scale(0.965)
        .press_brightness(0.87)
        .label(title)
        .focusable(true)
        .checked(active)
        .gap(8.)
        .items_center()
        .px(8.)
        .radius(theme::RADIUS)
        .fill(if active { p.well } else { p.well.alpha(0.) })
        .hover_fill(p.well)
        .child(icon.badge(p, 26.))
        .child(
            text(title)
                .font(theme::STRONG)
                .color(if active { p.text } else { p.soft }),
        )
        .child(el().grow(1.))
        .child(p.tab_marker(active))
}

fn tool_icon(label: &str) -> Option<Icon> {
    Some(match label {
        v if v == tr!("devices.install_firmware") => Icon::Firmware,
        v if v == tr!("devices.add_virtual") => Icon::Keyboard,
        v if v == tr!("app.app_settings") => Icon::AppSettings,
        v if v == tr!("overlay.overlay") => Icon::Layers,
        v if v == tr!("layout.exit_keyboard_view") => Icon::Collapse,
        v if v == tr!("firmware.back_to_keyboard") => Icon::Back,
        v if v == tr!("layout.rename") => Icon::Edit,
        v if v == tr!("layout.apply_name") => Icon::Check,
        v if v == tr!("layout.cancel_rename") => Icon::Close,
        v if v == tr!("layout.copy_from") || v == tr!("macros.clone") => Icon::Copy,
        v if v == tr!("dialogs.clear") || v == tr!("layout.delete") => Icon::Delete,
        v if v == tr!("actions.new") => Icon::Add,
        _ => return None,
    })
}

pub fn primary_tool(
    p: &Palette,
    key: &str,
    label: &str,
    action: impl Fn(&mut State) + 'static,
) -> El {
    if p.dark {
        tool(p, key, label, true, action)
    } else {
        primary(p, key, label, true, action)
    }
}

pub fn tool(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let icon = tool_icon(label);
    if icon.is_none() && !p.dark {
        return outline(p, key, label, enabled, action);
    }
    let ink = if enabled { p.text } else { p.faint };
    let b = pressable(el(), key.into(), label, enabled)
        .h(36.0)
        .center()
        .radius(theme::RADIUS);
    let b = match icon {
        Some(icon) => {
            let b = b.w(36.).help(label).child(if enabled {
                icon.badge(p, 28.)
            } else {
                icon.draw(p.faint, 18.)
            });
            if label == tr!("actions.new") && enabled {
                b.fill(p.sidebar.alpha(0.5))
                    .border_gradient(2., p.gradient.start, p.gradient.end)
            } else {
                b.fill(p.tool)
            }
        }
        None => b
            .px(12.0)
            .border(1.0, p.line)
            .fill(p.sidebar.alpha(0.2))
            .child(text(label).font(theme::TOOL).color(ink)),
    };
    if enabled {
        b.hover_fill(p.tool_hover).on_press(action)
    } else {
        b
    }
}

pub fn row_tool(
    p: &Palette,
    key: impl Into<String>,
    icon: &str,
    label: &str,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let size = if crate::ui::room() < crate::ui::COMPACT_HEADER {
        38.
    } else {
        32.
    };
    tool(p, key, icon, true, action)
        .size(size, size)
        .label(label)
        .help(label)
        .fill(p.tool.alpha(0.))
}

/// A label with a tick box, as in the shortcut row of the key picker.
#[cfg(not(target_arch = "wasm32"))]
pub fn check(
    p: &Palette,
    key: &str,
    label: &str,
    hint: &str,
    on: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let name = text(label)
        .wrap()
        .shrink()
        .font(theme::STRONG)
        .color(if enabled { p.text } else { p.faint });
    row()
        .items_center()
        .gap(4.)
        .shrink()
        .child(super::surface::info(p, hint))
        .child(check_with(p, key, label, name, on, enabled, action).shrink())
}

/// A tick box whose visible label is `shown`, such as an icon; `label` names it for readers.
pub fn check_with(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    shown: El,
    on: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let tick = if on {
        rune::Shape::new().stroke_svg("M4 9 7.5 12.5 14 5", 2.0, rune::LineCap::Round, p.tick)
    } else {
        rune::Shape::new()
    };
    let b = pressable(row(), key.into(), label, enabled)
        .gap(6.0)
        .items_center()
        .h(36.0)
        .px(4.0)
        .radius(theme::RADIUS)
        .checked(on)
        .child(shown)
        .child(
            el().size(18.0, 18.0)
                .radius(3.0)
                .fill(if on { p.primary } else { p.sidebar.alpha(0.3) })
                .border(1.0, if on { p.accent_soft } else { p.faint })
                .shape(tick),
        );
    if enabled {
        b.hover_fill(p.tool_hover).on_press(action)
    } else {
        b
    }
}

/// A selectable chip, as used for options and key choices.
pub fn layer_grid(count: u8, gap: f32) -> El {
    if !crate::ui::narrow() {
        return row().gap(gap).items_center().flex_wrap().shrink();
    }
    let count = usize::from(count).max(1);
    let columns = if count > 5 && crate::ui::room() < 500. {
        count.div_ceil(2)
    } else {
        count
    };
    el().w_full().equal_columns(columns).gap(gap)
}

pub fn layer_button(chip: El) -> El {
    let chip = chip.px(0.).py(0.).center();
    if crate::ui::narrow() {
        chip.h(40.)
    } else {
        chip.size(34., 34.)
    }
}

pub fn chip(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let shown = text(label).font(theme::BODY).color(if !enabled {
        p.faint
    } else if selected {
        p.on_selected
    } else {
        p.soft
    });
    chip_with(p, key, label, shown, selected, enabled, action)
}

/// A chip that shows `shown` in place of its label.
pub fn chip_with(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    shown: El,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let b = pressable(el(), key.into(), label, enabled)
        .px(12.0)
        .py(7.0)
        .radius(theme::RADIUS)
        .checked(selected)
        .fill(if selected { p.selected } else { p.chip })
        .child(shown);
    if !enabled && !p.dark {
        return b.fill(p.panel);
    }
    let b = p.frame(b, if selected { p.accent } else { p.line });
    if enabled {
        b.hover_fill(if selected {
            p.option_hover(true)
        } else {
            p.chip_hover
        })
        .on_press(action)
    } else {
        b
    }
}

pub fn switch(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    on: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let size = if crate::ui::room() < 960. { 22. } else { 16. };
    let knob = el()
        .size(size, size)
        .radius(size / 2.)
        .fill(if on { p.tick } else { p.faint });
    pressable(row(), key.into(), label, true)
        .size(size + 24., size + 6.)
        .radius((size + 6.) / 2.)
        .padding(3.0)
        .fill(if on { p.primary } else { p.line })
        .border(1., if on { p.accent } else { p.line })
        .checked(on)
        .on_press(action)
        .child(el().grow(if on { 1.0 } else { 0.0 }))
        .child(knob)
}

pub(crate) const FINE_DRAG_SCALE: f32 = 1. / 50.;

pub fn drag_position(d: &mut rune::Drag, fine: bool, start: [f32; 2]) -> [f32; 2] {
    let [last_x, last_y, x, y] = d.data_rect();
    let [x, y] = if matches!(d.phase, Phase::Down) {
        if fine {
            [start[0] * d.w, start[1] * d.h]
        } else {
            [d.x, d.y]
        }
    } else {
        let speed = if fine { FINE_DRAG_SCALE } else { 1. };
        [x + (d.x - last_x) * speed, y + (d.y - last_y) * speed]
    };
    let point = [x.clamp(0., d.w), y.clamp(0., d.h)];
    d.set_data_rect([d.x, d.y, point[0], point[1]]);
    point
}

pub fn fine_arrows(control: El, adjust: impl Fn(&mut State, i32, i32) + 'static) -> El {
    control.on_key_preview(move |s: &mut State, event, _| {
        if !event.mods.shift
            || event.mods.cmd
            || event.mods.alt
            || event.mods.ctrl
            || event.mods.logo
        {
            return false;
        }
        let (x, y) = match event.key {
            rune::Key::Left => (-1, 0),
            rune::Key::Right => (1, 0),
            rune::Key::Down => (0, -1),
            rune::Key::Up => (0, 1),
            _ => return false,
        };
        adjust(s, x, y);
        true
    })
}

pub fn colour_picker(
    mut picker: El,
    hsv: rune_kit::Hsv,
    apply: fn(&mut State, rune_kit::Hsv),
) -> El {
    fn wire(el: &mut El, hsv: rune_kit::Hsv, apply: fn(&mut State, rune_kit::Hsv)) {
        let start = match el.key_ref() {
            Some("square") => [hsv.s, 1. - hsv.v],
            Some("hue") => [hsv.h / 360., 0.],
            _ => {
                for child in &mut el.children {
                    wire(child, hsv, apply);
                }
                return;
            }
        };
        let hue = el.key_ref() == Some("hue");
        *el = fine_arrows(std::mem::replace(el, rune::el()), move |s, x, y| {
            let mut colour = hsv;
            if hue {
                colour.h = (colour.h + (x + y) as f32).clamp(0., 360.);
            } else {
                colour.s = (colour.s + x as f32 / 255.).clamp(0., 1.);
                colour.v = (colour.v + y as f32 / 255.).clamp(0., 1.);
            }
            apply(s, colour);
        });
        if let Some(handler) = el.handlers.on_drag.take() {
            el.handlers.on_drag = Some(std::rc::Rc::new(move |s, drag, tx| {
                [drag.x, drag.y] = drag_position(drag, tx.mods().shift, start);
                handler(s, drag, tx);
            }));
        }
    }
    wire(&mut picker, hsv, apply);
    picker
}

/// A slider. `set` receives the position in `0.0..=1.0` while dragging.
pub fn slider(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    fraction: f32,
    set: impl Fn(&mut State, f32, bool) + 'static,
    step: impl Fn(&mut State, i32, bool) + Copy + 'static,
) -> El {
    let fraction = fraction.clamp(0.0, 1.0);
    let track = row()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .items_center()
        .fill(p.line)
        .child(el().w_frac(fraction).h(6.0).radius(3.0).fill(p.accent))
        .child(
            el().size(16.0, 16.0)
                .ml(-8.0)
                .radius(8.0)
                .fill(p.card)
                .border(2.5, p.accent_soft),
        );
    let slider = row()
        .key(key.into())
        .role("slider")
        .label(label)
        .focusable(true)
        .range_value(f64::from(fraction), 0.0, 1.0)
        .grow(1.0)
        .min_w(96.)
        .h(if crate::ui::room() < 960. { 34. } else { 22. })
        .items_center()
        .on_drag(
            move |s: &mut State, drag: &mut rune::Drag, tx: &mut rune::Tx| {
                if drag.w > 0. && !drag.cancelled() {
                    let fine = tx.mods().shift;
                    let [x, _] = drag_position(drag, fine, [fraction, 0.]);
                    if fine {
                        drag.data = 1.;
                    }
                    set(s, x / drag.w, drag.data == 1.);
                }
            },
        )
        .on_step(move |s: &mut State, by: i32, _: &mut rune::Tx| step(s, by, false))
        .child(track);
    fine_arrows(slider, move |s, x, y| step(s, x + y, true))
}

pub fn field(
    p: &Palette,
    key: impl Into<String>,
    label: &str,
    edit: &TextEdit,
    width: f32,
    bind: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
    submit: impl Fn(&mut State) + 'static,
) -> El {
    text_input(edit, theme::BODY)
        .key(key.into())
        .label(label)
        .placeholder(label, p.faint)
        .color(p.text)
        .w(width)
        .px(10.0)
        .py(8.0)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .border(1.0, p.line)
        .on_edit(bind)
        .on_submit(move |s: &mut State, _: &mut rune::Tx| submit(s))
}

/// A caption above a control.
pub fn labelled(p: &Palette, label: &str, control: El) -> El {
    col()
        .gap(6.0)
        .child(text(label).font(theme::SMALL).color(p.muted))
        .child(control)
}

/// A usage bar with a caption such as `12 / 70`.
pub fn meter(p: &Palette, label: &str, used: usize, total: usize) -> El {
    let fraction = if total == 0 {
        0.0
    } else {
        (used as f32 / total as f32).clamp(0.0, 1.0)
    };
    let fill = if fraction > 0.99 {
        p.bad
    } else if fraction > 0.95 {
        p.warn
    } else {
        p.good
    };
    let lit = (fraction * 14.0).ceil() as usize;
    let mut ticks = row().gap(2.0).items_center();
    for i in 0..14 {
        ticks =
            ticks.child(
                el().size(2.0, 10.0)
                    .radius(1.0)
                    .fill(if i < lit { fill } else { p.line }),
            );
    }
    col()
        .h(44.0)
        .px(12.0)
        .gap(3.0)
        .justify_center()
        .radius(4.0)
        .border(1.0, p.line)
        .help(tr!("actions.used_of_total", used = used, total = total))
        .child(text(label).font(theme::TINY).color(p.text))
        .child(
            row().gap(8.0).items_center().child(ticks).child(
                text(format!("{:.0}%", fraction * 100.0))
                    .font(theme::TINY)
                    .color(p.text),
            ),
        )
}

fn compact_tiles() -> bool {
    crate::ui::room() < 460.
}

pub fn tile_grid(items: impl IntoIterator<Item = El>) -> El {
    el().w_full()
        .auto_fill_columns(if compact_tiles() { 104. } else { 140. })
        .gap(6.)
        .children(items)
}

pub fn line_icon(p: &Palette, path: &str, selected: bool) -> El {
    super::icons::line(path, if selected { p.on_selected } else { p.soft }, 18.)
}

pub fn tile(
    p: &Palette,
    key: String,
    label: &str,
    icon: El,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let ink = if !enabled {
        p.faint
    } else if selected {
        p.on_selected
    } else {
        p.text
    };
    let compact = compact_tiles();
    let base = if compact {
        col().min_h(54.).gap(3.).center().px(2.)
    } else {
        row().items_center().gap(6.).min_h(36.).px(8.)
    };
    let b = pressable(base, key, label, enabled)
        .py(6.)
        .checked(selected)
        .radius(theme::RADIUS)
        .fill(if selected { p.selected } else { p.well })
        .border(1., if selected { p.accent } else { p.line })
        .child(icon);
    let b = if label.is_empty() {
        b.justify_center()
    } else {
        b.child(
            text(label)
                .font(if compact { theme::SMALL } else { theme::TOOL })
                .color(ink)
                .shrink()
                .wrap(),
        )
    };
    if enabled {
        b.hover_fill(if selected {
            p.option_hover(true)
        } else {
            p.chip_hover
        })
        .on_press(action)
    } else {
        b
    }
}

pub const GUTTER: f32 = 14.;

pub trait Scroll {
    fn vertical(self, p: &Palette) -> El;
    fn horizontal(self, p: &Palette) -> El;
}

fn bar(p: &Palette) -> ScrollBarStyle {
    ScrollBarStyle::native(p.faint.alpha(0.75), p.muted)
        .gutter()
        .width(5.)
        .hover_width(8.)
        .always_visible()
}

impl Scroll for El {
    #[track_caller]
    fn vertical(self, p: &Palette) -> El {
        self.scroll(rune::ScrollSpec::default())
            .scroll_bar_styled(bar(p))
            .pr(GUTTER)
    }

    #[track_caller]
    fn horizontal(self, p: &Palette) -> El {
        self.scroll_x()
            .scroll_bar_styled(bar(p).horizontal())
            .pb(12.)
    }
}
