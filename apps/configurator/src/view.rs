//! Views laid out after Bazecor: a navigation rail, a page header and cards.
//! Under `rune dev`, edits to function bodies in this file patch live without restarting.

use rune::tok::type_;
use rune::{Cx, El, TextStyle, col, el, row, text};

use crate::theme::{Palette, dark};
use crate::{Link, Page, State};

const HEADLINE: TextStyle = TextStyle::new(22.0, 600.0);
const BIG: TextStyle = TextStyle::new(40.0, 600.0);

pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let p = dark();
    row()
        .w_full()
        .h_full()
        .fill(p.page)
        .child(rail(s, &p))
        .child(
            col()
                .grow(1.0)
                .h_full()
                .min_h(0.0)
                .padding(32.0)
                .gap(24.0)
                .child(text(s.page.title()).font(HEADLINE).color(p.text))
                .child(page(s, &p)),
        )
}

fn rail(s: &State, p: &Palette) -> El {
    let mut nav = col().gap(4.0);
    for page in Page::ALL {
        let active = page == s.page;
        nav = nav.child(
            el().key(format!("nav/{page:?}"))
                .role("button")
                .label(page.title())
                .focusable(true)
                .w_full()
                .px(14.0)
                .py(10.0)
                .radius(8.0)
                .fill(if active { p.raised } else { p.sidebar })
                .hover_fill(p.card)
                .on_press(move |s: &mut State| s.page = page)
                .child(text(page.title()).font(type_::LABEL).color(if active {
                    p.accent_soft
                } else {
                    p.muted
                })),
        );
    }
    col()
        .w(220.0)
        .h_full()
        .padding(16.0)
        .gap(24.0)
        .fill(p.sidebar)
        .child(
            col()
                .gap(2.0)
                .child(text("Configurator").font(type_::TITLE).color(p.text))
                .child(text("Rust firmware").font(type_::LABEL).color(p.pink)),
        )
        .child(nav)
}

fn page(s: &State, p: &Palette) -> El {
    match s.page {
        Page::Devices => devices(s, p),
        other => card(
            p,
            "Not available yet",
            col().child(
                text(match other {
                    Page::Firmware => {
                        "Flashing will use the loader link proven on the Keyboards page."
                    }
                    _ => "Editing needs the HID configuration protocol planned for the firmware.",
                })
                .font(type_::BODY)
                .color(p.muted),
            ),
        ),
    }
}

fn devices(s: &State, p: &Palette) -> El {
    let keyboard = col()
        .gap(12.0)
        .child(status(p, &s.keyboard))
        .child(note(
            p,
            "Opens the vendor HID collection, usage page 0xFF00, over WebHID. Layer Lens reports arrive on it now. Settings edits will use the same channel.",
        ))
        .child(button(
            p,
            "connect-keyboard",
            "Connect keyboard",
            ready(&s.keyboard),
            State::connect_keyboard,
        ))
        .child(
            row()
                .gap(16.0)
                .items_center()
                .child(text("Active layer").font(type_::LABEL).color(p.muted))
                .child(
                    text(s.layer.map_or("None".into(), |l| (u16::from(l) + 1).to_string()))
                        .font(BIG)
                        .color(p.accent_soft),
                ),
        );
    let loader = col()
        .gap(12.0)
        .child(status(p, &s.loader))
        .child(note(
            p,
            "Put the keyboard in its loader first. This asks the loader to compare its own code with a known CRC32 over Web Serial. It reads only and changes nothing.",
        ))
        .child(button(
            p,
            "identify-loader",
            "Identify loader",
            ready(&s.loader),
            State::identify_loader,
        ));
    let mut log = col().gap(6.0);
    if s.events.is_empty() {
        log = log.child(text("No events yet.").font(type_::BODY).color(p.muted));
    }
    for (i, line) in s.events.iter().enumerate().rev() {
        log = log.child(
            text(line.clone())
                .key(format!("event/{i}"))
                .font(type_::MONO_CAPTION)
                .color(p.text),
        );
    }
    col()
        .gap(16.0)
        .grow(1.0)
        .min_h(0.0)
        .child(
            row()
                .gap(16.0)
                .w_full()
                .child(card(p, "Keyboard", keyboard).grow(1.0).shrink())
                .child(card(p, "Loader", loader).grow(1.0).shrink()),
        )
        .child(card(p, "Events", log).grow(1.0).min_h(0.0))
}

fn ready(link: &Link) -> bool {
    matches!(link, Link::Idle | Link::Failed(_) | Link::Connected(_))
}

fn status(p: &Palette, link: &Link) -> El {
    let (label, color) = match link {
        Link::Unsupported => (
            "This browser or build cannot reach USB devices. Use Chrome or Edge on a secure page."
                .into(),
            p.warn,
        ),
        Link::Idle => ("Ready".into(), p.muted),
        Link::Waiting => ("Waiting for the browser".into(), p.accent_soft),
        Link::Connected(what) => (what.clone(), p.good),
        Link::Failed(why) => (why.clone(), p.bad),
    };
    text(label).font(type_::BODY).color(color).wrap().w_full()
}

fn note(p: &Palette, line: &'static str) -> El {
    text(line).font(type_::BODY).color(p.muted).wrap().w_full()
}

fn button(
    p: &Palette,
    key: &'static str,
    label: &'static str,
    enabled: bool,
    action: fn(&mut State),
) -> El {
    let b = el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(enabled)
        .self_start()
        .px(18.0)
        .py(10.0)
        .radius(8.0)
        .fill(if enabled { p.accent } else { p.raised })
        .child(text(label).font(type_::TITLE).color(p.text));
    if enabled {
        b.hover_fill(p.accent_soft).on_press(action)
    } else {
        b
    }
}

fn card(p: &Palette, title: &'static str, body: El) -> El {
    col()
        .padding(20.0)
        .gap(16.0)
        .radius(12.0)
        .fill(p.card)
        .border(1.0, p.line)
        .child(text(title).font(type_::SECTION).color(p.muted))
        .child(body)
}
