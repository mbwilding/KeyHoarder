//! The navigation rail.

use crate::app::{Link, Page, State};
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

pub const WIDTH: f32 = 120.0;

fn glyph(page: Page) -> &'static str {
    match page {
        Page::Layout => "⌨",
        Page::Macros => "▶",
        Page::Superkeys => "⚡",
        Page::Combos => "✚",
        Page::Firmware => "⬆",
        Page::Devices => "⌂",
        Page::Preferences => "⚙",
    }
}

fn item(s: &State, p: &Palette, page: Page) -> El {
    let active = s.page == page;
    let enabled = !page.needs_keyboard() || s.ready().is_some();
    let color = if !enabled {
        p.line
    } else if active {
        p.text
    } else {
        p.faint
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
        .grow(1.0)
        .py(10.0)
        .gap(4.0)
        .items_center()
        .radius(theme::RADIUS)
        .child(text(glyph(page)).font(theme::TITLE).color(color))
        .child(words);
    let tile = if enabled {
        tile.hover_fill(p.chip)
            .on_press(move |s: &mut State| s.go(page))
    } else {
        tile
    };
    let bar = el().w(3.0).h(42.0).radius(2.0);
    row()
        .w_full()
        .items_center()
        .gap(4.0)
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
    row()
        .key("link-status")
        .gap(6.0)
        .items_center()
        .justify_center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(dot))
        .child(text(line).font(theme::SMALL).color(p.muted))
}

pub fn rail(s: &State, p: &Palette) -> El {
    let mut top = col().gap(6.0).w_full();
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
        .pl(8.0)
        .py(16.0)
        .gap(16.0)
        .fill(p.sidebar)
        .child(
            col()
                .items_center()
                .gap(2.0)
                .pr(8.0)
                .child(text("Configurator").font(theme::STRONG).color(p.text))
                .child(text("Rust firmware").font(theme::TINY).color(p.pink)),
        )
        .child(top)
        .child(el().grow(1.0))
        .child(item(s, p, Page::Preferences))
        .child(el().pr(8.0).w_full().child(status(s, p)))
}
