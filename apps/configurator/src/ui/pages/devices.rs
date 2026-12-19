//! Keyboard Manager: connect, see what is connected and its state.

use crate::app::{Link, State};
use crate::device;
use crate::ui::components::{controls, surface};
use crate::ui::theme::{self, Palette};
use crate::ui::{header, pages::body};
use config_protocol::Side;
use rune::{El, col, el, row, text};

fn fact(p: &Palette, label: &str, value: impl Into<String>) -> El {
    row()
        .gap(12.0)
        .child(
            el().w(110.0)
                .child(text(label).font(theme::SMALL).color(p.muted)),
        )
        .child(text(value.into()).font(theme::BODY).color(p.text))
}

pub fn side(p: &Palette, name: &str, side: &Side) -> El {
    let state = if side.connected {
        "Connected"
    } else {
        "Not connected"
    };
    let battery = match side.level {
        Some(level) => format!("{level} %"),
        None => "No battery reading".into(),
    };
    col()
        .key(format!("side/{name}"))
        .gap(4.0)
        .padding(14.0)
        .grow(1.0)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .child(text(name).font(theme::STRONG).color(p.text))
        .child(
            text(state)
                .font(theme::SMALL)
                .color(if side.connected { p.good } else { p.muted }),
        )
        .child(text(battery).font(theme::SMALL).color(p.soft))
}

fn connection(s: &State, p: &Palette) -> El {
    let (line, color) = match &s.link {
        Link::Idle if device::supported() => ("Ready to connect.".to_string(), p.muted),
        Link::Idle => (
            "This build or browser cannot reach USB keyboards. Use Chrome or Edge on a secure page, or the Linux desktop build."
                .to_string(),
            p.warn,
        ),
        Link::Connecting => ("Connecting".to_string(), p.accent_soft),
        Link::Connected(name) => (name.clone(), p.good),
        Link::Failed(why) => (why.clone(), p.bad),
    };
    let open = s.port.is_open();
    let mut buttons = row().gap(10.0);
    if open {
        buttons = buttons
            .child(controls::outline(
                p,
                "disconnect",
                "Disconnect",
                true,
                State::disconnect,
            ))
            .child(controls::outline(
                p,
                "reload",
                "Read settings again",
                !s.loading,
                State::reload,
            ));
    } else {
        buttons = buttons
            .child(controls::primary(
                p,
                "connect-keyboard",
                "Connect keyboard",
                device::supported(),
                State::connect,
            ))
            .child(controls::outline(
                p,
                "connect-demo",
                "Use a simulated keyboard",
                true,
                State::connect_demo,
            ));
    }
    col()
        .gap(14.0)
        .child(
            text(line)
                .key("link-line")
                .font(theme::BODY)
                .color(color)
                .wrap()
                .w_full(),
        )
        .child(surface::note(
            p,
            "The keyboard is configured over its HID configuration interface. Edits apply at once and stay until the keyboard restarts; Save to keyboard writes them to flash.",
        ))
        .child(buttons)
}

fn details(s: &State, p: &Palette) -> El {
    let Some(kb) = s.ready() else {
        return surface::note(p, "Nothing connected.");
    };
    let d = &kb.device;
    let mut facts = col()
        .gap(8.0)
        .child(fact(
            p,
            "Keyboard",
            kb.layout.map_or("Unknown model", |l| l.name),
        ))
        .child(fact(
            p,
            "Identity",
            format!("{} / {} / {}", d.vendor, d.model, d.board),
        ))
        .child(fact(p, "Firmware", d.version.clone()))
        .child(fact(p, "Protocol", d.protocol.to_string()))
        .child(fact(
            p,
            "Matrix",
            format!(
                "{} rows, {} columns, {} layers",
                d.rows, d.columns, d.layers
            ),
        ))
        .child(fact(
            p,
            "Settings store",
            kb.save
                .map_or("Unknown".into(), |state| format!("{state:?}")),
        ))
        .child(fact(
            p,
            "Active layer",
            kb.active_layer
                .map_or("Unknown".into(), |l| kb.layer_title(l)),
        ));
    if kb.layout.is_none() {
        facts = facts.child(surface::note(
            p,
            "This Configurator has no manifest for the model, so the keys are drawn as a plain matrix.",
        ));
    }
    if let Some(sides) = &kb.sides {
        facts = facts.child(
            row()
                .gap(12.0)
                .pt(6.0)
                .child(side(p, "Left half", &sides[0]))
                .child(side(p, "Right half", &sides[1])),
        );
    }
    facts
}

fn log(s: &State, p: &Palette) -> El {
    let mut log = col().gap(5.0);
    if s.events.is_empty() {
        log = log.child(text("No events yet.").font(theme::BODY).color(p.muted));
    }
    for (i, line) in s.events.iter().enumerate().rev() {
        log = log.child(
            text(line.clone())
                .key(format!("event/{i}"))
                .font(theme::SMALL)
                .color(p.soft),
        );
    }
    log
}

pub fn view(s: &State, p: &Palette) -> El {
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(24.0)
        .child(header(s, p, el()))
        .child(body(
            p,
            col()
                .gap(16.0)
                .child(
                    row()
                        .gap(16.0)
                        .w_full()
                        .child(
                            surface::card(p, "Connection", connection(s, p))
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(
                            surface::card(p, "Keyboard", details(s, p))
                                .grow(1.0)
                                .shrink(),
                        ),
                )
                .child(surface::card(p, "Events", log(s, p))),
        ))
}
