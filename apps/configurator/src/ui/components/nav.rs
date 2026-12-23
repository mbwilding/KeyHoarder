//! Keyboard selection and editor commands.

use crate::app::{Link, Page, State};
use crate::ui::components::controls::Scroll;
use crate::ui::theme::{self, Palette};
use rune::{Color, El, Shape, col, el, row, text};

/// Line icons drawn here, so they need no symbol font in the browser.
fn icon(page: Page, color: Color) -> El {
    let path = match page {
        Page::Layout => {
            "M4 9h24a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V11a2 2 0 0 1 2-2z \
             M7 14h2M12 14h2M17 14h2M22 14h3M7 18h2M12 18h2M17 18h2M22 18h3M10 22h12"
        }
        Page::Firmware => {
            "M10 10h12v12H10zM14 14h4v4h-4zM13 10V5M19 10V5M13 27v-5M19 27v-5M10 13H5M10 19H5M27 13h-5M27 19h-5"
        }
        Page::Devices => "M4 15 16 5l12 10M7 13v13h18V13M13 26v-8h6v8",
        Page::Preferences => "M8 4v24M16 4v24M24 4v24M5 10h6M13 20h6M21 13h6",
    };
    el().size(26.0, 26.0).shape(
        Shape::new()
            .stroke_svg(path, 1.5, rune::LineCap::Round, color)
            .view_box(32.0, 32.0),
    )
}

fn command(
    p: &Palette,
    key: String,
    title: &str,
    image: El,
    action: impl Fn(&mut State) + 'static,
) -> El {
    el().size(36., 36.)
        .hover_fill(p.surface_hover())
        .key(key)
        .role("button")
        .label(title)
        .help(title)
        .focusable(true)
        .center()
        .radius(theme::RADIUS)
        .child(image)
        .on_press(action)
}

fn item(p: &Palette, page: Page) -> El {
    command(
        p,
        format!("nav/{page:?}"),
        page.title(),
        icon(page, p.soft),
        move |s| s.go(page),
    )
}

fn selector(s: &State, p: &Palette) -> El {
    use super::select;
    let multiple = s.sessions().count() > 1;
    let trigger = p
        .frame(row(), p.line)
        .key("keyboard-select")
        .role("button")
        .focusable(true)
        .label("Choose keyboard")
        .w(if crate::ui::narrow() {
            (crate::ui::room() - 184.).clamp(100., 142.)
        } else {
            198.
        })
        .h(40.)
        .px(10.)
        .items_center()
        .gap(8.)
        .radius(theme::RADIUS)
        .fill(if p.dark {
            p.sidebar.alpha(0.25)
        } else {
            p.well
        })
        .hover_fill(if p.dark { p.raised } else { p.tool_hover })
        .hover_border(p.accent)
        .child(
            text(s.session_name())
                .font(theme::STRONG)
                .color(p.text)
                .grow(1.)
                .shrink()
                .truncate(),
        )
        .child(
            el().size(14., 14.).shape(
                Shape::new()
                    .stroke_svg("M2 4l5 5 5-5", 1.5, rune::LineCap::Round, p.soft)
                    .view_box(14., 14.),
            ),
        )
        .on_press(move |s: &mut State| {
            if multiple {
                s.manager.menu = !s.manager.menu
            } else {
                s.go(Page::Devices)
            }
        });
    let menu = s.manager.menu.then(|| {
        let mut list = col()
            .key("keyboard-list")
            .w(246.)
            .max_h(330.)
            .padding(5.)
            .gap(3.)
            .fill(p.raised)
            .radius(8.)
            .border(1., p.line)
            .anchored(
                "keyboard-select",
                rune::Side::Bottom,
                rune::Align::Start,
                6.,
            );
        for session in s.sessions() {
            let id = session.id;
            let name = session.session_name();
            let sub = session.device.as_ref().map_or_else(
                || "Virtual keyboard".to_string(),
                crate::device::Found::description,
            );
            list = list.child(
                col()
                    .key(format!("switch/{id}"))
                    .role("option")
                    .label(name.clone())
                    .focusable(true)
                    .px(12.)
                    .py(8.)
                    .gap(3.)
                    .radius(theme::RADIUS)
                    .fill(if s.id == id { p.selected } else { p.raised })
                    .hover_fill(p.option_hover(s.id == id))
                    .child(text(name).font(theme::STRONG).color(p.text))
                    .child(text(sub).font(theme::SMALL).color(if s.id == id {
                        p.on_selected
                    } else {
                        p.muted
                    }))
                    .on_press(move |s: &mut State| s.edit_session(id)),
            );
        }
        list.child(super::controls::tool(
            p,
            "manage-keyboards",
            "Manage keyboards",
            true,
            |s| s.go(Page::Devices),
        ))
        .vertical(p)
    });
    select::dropdown(trigger, menu, |s| s.manager.menu = false)
}

/// Whether a keyboard is connected, or its battery levels once they are known.
pub fn status(s: &State, p: &Palette) -> El {
    let (dot, line) = match &s.link {
        Link::Idle => (p.faint, "No keyboard"),
        Link::Connecting => (p.warn, "Connecting"),
        Link::Connected(_) => (p.good, "Connected"),
        Link::Failed(_) => (p.bad, "Failed"),
    };
    let compact = crate::ui::room() < 360.;
    let group = p
        .frame(row(), p.line)
        .h(p.button_height())
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.sidebar.alpha(0.18));
    let marker = |colour| el().size(7., 7.).radius(4.).fill(colour);
    let Some(sides) = s.ready().and_then(|kb| kb.battery_sides()) else {
        return group
            .key("link-status")
            .gap(7.)
            .px(10.)
            .child(marker(dot))
            .child(text(line).font(theme::SMALL).color(p.soft));
    };
    let mut group = group.key("battery-status");
    for (index, side) in sides.iter().enumerate() {
        let name = if sides.len() == 1 {
            "Keyboard"
        } else {
            ["Left", "Right"][index]
        };
        let status = if side.connected {
            "Connected"
        } else {
            "Disconnected"
        };
        let (level, ink) = match side.level {
            Some(value) if value <= 15 => (format!("{value}%"), p.bad),
            Some(value) => (format!("{value}%"), p.text),
            None => (String::new(), p.muted),
        };
        let hint = match side.level {
            Some(_) => format!("{name} · {status} · {level}"),
            None => format!("{name} · {status} · No battery reading"),
        };
        if index > 0 {
            group = group.child(el().size(1., 18.).fill(p.line));
        }
        group = group.child(
            row()
                .key(format!("battery/{index}"))
                .h(p.button_height() - 2.)
                .px(if compact { 5. } else { 10. })
                .gap(if compact { 3. } else { 5. })
                .center()
                .label(hint.clone())
                .help(hint)
                .child(marker(if side.connected { p.good } else { p.faint }))
                .children(
                    (sides.len() == 2)
                        .then(|| text(["L", "R"][index]).font(theme::SMALL).color(p.soft)),
                )
                .children(
                    (sides.len() == 1 && side.level.is_none())
                        .then(|| text(status).font(theme::SMALL).color(p.soft)),
                )
                .children(
                    side.level
                        .map(|_| text(level).font(theme::SMALL).color(ink)),
                ),
        );
    }
    group
}

pub fn logo(p: &Palette, size: f32) -> El {
    let g = p.gradient;
    let u = size / 52.0;
    el().size(size, size)
        .radius(13.0 * u)
        .gradient(g.start, g.end)
        .child(
            el().pin(Some(6.0 * u), Some(3.0 * u), Some(6.0 * u), Some(9.0 * u))
                .radius(9.0 * u)
                .fill(Color::WHITE.alpha(0.18)),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).shape(
                rune::Shape::new()
                    .stroke_svg(
                        "M15 17h22M15 29h22",
                        3.5,
                        rune::LineCap::Round,
                        p.on_dark.alpha(0.75),
                    )
                    .stroke_svg(
                        "M31 17h.01M21 29h.01",
                        10.5,
                        rune::LineCap::Round,
                        p.on_dark,
                    )
                    .view_box(52.0, 52.0),
            ),
        )
}

pub fn bar(s: &State, p: &Palette) -> El {
    let mut firmware = item(p, Page::Firmware);
    if let Some(version) = s.available_update() {
        let title = format!("Firmware {version} available");
        firmware = firmware.label(title.clone()).help(title).child(
            super::controls::update_badge(p, 18.)
                .key("firmware-badge")
                .absolute(21., -2.)
                .inert(),
        );
    }
    row()
        .items_center()
        .gap(6.)
        .child(
            logo(p, 36.)
                .key("nav/Devices")
                .role("button")
                .label("Keyboard Manager")
                .help("KeyHoarder · Manage keyboards")
                .focusable(true)
                .on_press(|s: &mut State| s.go(Page::Devices)),
        )
        .child(selector(s, p))
        .child(item(p, Page::Preferences))
        .child(firmware)
        .child(command(
            p,
            "expand".into(),
            "Expand keyboard",
            super::controls::line_icon(p, "M9 4H4v5M15 4h5v5M4 15v5h5M20 15v5h-5", false)
                .size(24., 24.),
            State::toggle_expanded,
        ))
}
