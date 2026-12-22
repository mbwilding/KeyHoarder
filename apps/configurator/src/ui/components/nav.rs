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

fn item(p: &Palette, page: Page) -> El {
    el().key(format!("nav/{page:?}"))
        .role("button")
        .label(page.title())
        .help(page.title())
        .focusable(true)
        .size(40., 40.)
        .center()
        .radius(theme::RADIUS)
        .border(1., p.line)
        .fill(p.well)
        .hover_fill(p.chip_hover)
        .child(icon(page, p.soft))
        .on_press(move |s: &mut State| s.go(page))
}

fn selector(s: &State, p: &Palette) -> El {
    use super::select;
    let multiple = s.sessions().count() > 1;
    let trigger = row()
        .key("keyboard-select")
        .role("button")
        .focusable(true)
        .label("Choose keyboard")
        .w(if crate::ui::narrow() { 142. } else { 198. })
        .h(40.)
        .px(10.)
        .items_center()
        .gap(8.)
        .radius(theme::RADIUS)
        .fill(p.well)
        .border(1., p.line)
        .hover_fill(p.raised)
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
                    .hover_brightness(1.2)
                    .child(text(name).font(theme::STRONG).color(p.text))
                    .child(text(sub).font(theme::SMALL).color(if s.id == id {
                        p.accent_soft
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
    let link = row()
        .key("link-status")
        .gap(6.0)
        .items_center()
        .justify_center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(dot))
        .child(text(line).font(theme::SMALL).color(p.muted));
    let Some(sides) = s.ready().and_then(|kb| kb.battery_sides()) else {
        return link;
    };
    let mut pills = row().gap(4.0);
    for (index, side) in sides.iter().enumerate() {
        let (level, ink) = match side.level {
            Some(level) if level <= 15 => (format!("{level}%"), p.bad),
            Some(level) => (format!("{level}%"), p.text),
            None => ("?".into(), p.warn),
        };
        pills = pills.child(
            row()
                .key(format!("battery/{index}"))
                .w(46.0)
                .h(22.0)
                .gap(4.0)
                .center()
                .radius(3.0)
                .fill(p.faint.alpha(0.25))
                .children(
                    (sides.len() == 2)
                        .then(|| text(["L", "R"][index]).font(theme::TINY).color(p.muted)),
                )
                .child(text(level).font(theme::TINY).color(ink)),
        );
    }
    pills
}

pub fn logo(size: f32) -> El {
    thread_local! {
        static LOGO: rune::Pixels = rune::Pixels::from_rgba(
            112,
            112,
            include_bytes!(concat!(env!("OUT_DIR"), "/mark.rgba")).to_vec(),
        );
    }
    let edge = size * 64. / 56.;
    el().size(size, size)
        .center()
        .child(LOGO.with(|pixels| el().size(edge, edge).pixels(pixels)))
}

pub fn bar(s: &State, p: &Palette) -> El {
    row()
        .items_center()
        .gap(if crate::ui::room() < 360. { 6. } else { 10. })
        .child(
            logo(40.)
                .key("nav/Devices")
                .role("button")
                .label("Keyboard Manager")
                .help("KeyHoarder · Manage keyboards")
                .focusable(true)
                .on_press(|s: &mut State| s.go(Page::Devices)),
        )
        .child(selector(s, p))
        .child(item(p, Page::Preferences))
        .child(item(p, Page::Firmware))
}
