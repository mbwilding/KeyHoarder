//! The navigation rail.

use crate::app::{Link, Page, State};
use crate::ui::theme::{self, Palette};
use rune::{Color, El, Shape, col, el, row, text};

pub const WIDTH: f32 = 120.0;

/// Line icons drawn here, so they need no symbol font in the browser.
fn icon(page: Page, color: Color) -> El {
    let path = match page {
        Page::Layout => {
            "M4 9h24a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V11a2 2 0 0 1 2-2z \
             M7 14h2M12 14h2M17 14h2M22 14h3M7 18h2M12 18h2M17 18h2M22 18h3M10 22h12"
        }
        Page::Macros => {
            "M9 8h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2z \
             M3 12v8M29 12v8M12 13h2v2h-2zM18 13h2v2h-2zM12 20h8"
        }
        Page::Superkeys => "M19 3 8 18h7l-3 11 12-16h-7z",
        Page::Combos => "M4 6h12v12H4zM16 14h12v12H16zM10 22v4h2M22 6h4v4",
        Page::Firmware => {
            "M10 10h12v12H10zM14 14h4v4h-4zM13 10V5M19 10V5M13 27v-5M19 27v-5M10 13H5M10 19H5M27 13h-5M27 19h-5"
        }
        Page::Devices => "M4 15 16 5l12 10M7 13v13h18V13M13 26v-8h6v8",
        Page::Preferences => "M8 4v24M16 4v24M24 4v24M5 10h6M13 20h6M21 13h6",
    };
    el().size(32.0, 32.0)
        .shape(Shape::new().stroke_svg(path, 1.6, rune::LineCap::Round, color))
}

fn item(s: &State, p: &Palette, page: Page) -> El {
    let active = s.page == page;
    let enabled = !page.needs_keyboard() || s.ready().is_some();
    let color = if !enabled {
        p.line
    } else if active {
        p.nav_active
    } else {
        p.nav
    };
    let mut words = col().items_center();
    for word in page.title().split(' ') {
        words = words.child(text(word).font(theme::SMALL).color(color));
    }
    let tile = col()
        .key(format!("nav/{page:?}"))
        .role("button")
        .label(page.title())
        .focusable(enabled)
        .disabled(!enabled)
        .w(96.0)
        .py(12.0)
        .gap(6.0)
        .items_center()
        .radius(theme::RADIUS)
        .fill(if active {
            p.faint.alpha(0.15)
        } else {
            p.faint.alpha(0.0)
        })
        .child(icon(page, color))
        .child(words);
    let tile = if enabled {
        tile.hover_fill(p.faint.alpha(0.15))
            .on_press(move |s: &mut State| s.go(page))
    } else {
        tile
    };
    let bar = el().w(3.0).h(42.0).radius(2.0);
    row()
        .w_full()
        .items_center()
        .justify_between()
        .pl(12.0)
        .child(tile)
        .child(if active {
            bar.gradient(p.pink, p.violet)
        } else {
            bar
        })
}

fn status(s: &State, p: &Palette) -> El {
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
    let Some(sides) = s.ready().and_then(|kb| kb.sides.as_ref()) else {
        return link;
    };
    let mut pills = row().gap(4.0);
    for (name, side) in ["L", "R"].into_iter().zip(sides) {
        let (level, ink) = match side.level {
            Some(level) if level <= 15 => (format!("{level}%"), p.bad),
            Some(level) => (format!("{level}%"), p.text),
            None => ("?".into(), p.warn),
        };
        pills = pills.child(
            row()
                .w(46.0)
                .h(22.0)
                .gap(4.0)
                .center()
                .radius(3.0)
                .fill(p.faint.alpha(0.25))
                .child(text(name).font(theme::TINY).color(p.muted))
                .child(text(level).font(theme::TINY).color(ink)),
        );
    }
    col().gap(8.0).items_center().child(link).child(pills)
}

/// The application mark: a keycap carrying two sliders. Matches `assets/icon.svg`.
pub fn logo(p: &Palette, size: f32) -> El {
    let u = size / 52.0;
    el().size(size, size)
        .radius(13.0 * u)
        .gradient(p.pink, p.violet)
        .child(
            el().pin(Some(6.0 * u), Some(3.0 * u), Some(6.0 * u), Some(9.0 * u))
                .radius(9.0 * u)
                .fill(rune::Color::WHITE.alpha(0.18)),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).shape(
                rune::Shape::new()
                    .stroke_svg(
                        "M15 17h22M15 29h22",
                        3.5,
                        rune::LineCap::Round,
                        rune::Color::WHITE.alpha(0.75),
                    )
                    .stroke_svg(
                        "M31 17h.01M21 29h.01",
                        10.5,
                        rune::LineCap::Round,
                        rune::Color::WHITE,
                    )
                    .view_box(52.0, 52.0),
            ),
        )
}

pub fn rail(s: &State, p: &Palette) -> El {
    let mut top = col().gap(2.0).w_full();
    for page in [
        Page::Layout,
        Page::Macros,
        Page::Superkeys,
        Page::Combos,
        Page::Firmware,
        Page::Devices,
    ] {
        let supported =
            s.kb.as_ref()
                .and_then(|kb| kb.layout)
                .is_none_or(|l| match page {
                    Page::Macros => l.features.macros,
                    Page::Superkeys => l.features.superkeys,
                    Page::Combos => l.features.combos,
                    _ => true,
                });
        if supported {
            top = top.child(item(s, p, page));
        }
    }
    col()
        .w(WIDTH)
        .h_full()
        .pb(12.0)
        .fill(p.sidebar)
        .child(
            col()
                .h(104.0)
                .w_full()
                .center()
                .gap(6.0)
                .child(logo(p, 44.0))
                .child(text("Configurator").font(theme::SMALL).color(p.text)),
        )
        .child(top)
        .child(el().grow(1.0))
        .child(item(s, p, Page::Preferences))
        .child(col().pt(10.0).w_full().items_center().child(status(s, p)))
}
