//! Keyboard Manager: connect, see what is connected and its state.

use crate::app::{Link, State};
use crate::device;
use crate::ui::components::{
    controls,
    keyboard::{self, Face},
    surface,
};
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

/// A wide row with a title and a line under it, as in the "Add keyboard" card.
fn action(
    p: &Palette,
    key: &str,
    title: &str,
    line: &str,
    enabled: bool,
    run: impl Fn(&mut State) + 'static,
) -> El {
    let b = row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(enabled)
        .disabled(!enabled)
        .w_full()
        .h(68.0)
        .px(24.0)
        .gap(18.0)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.faint.alpha(0.15))
        .child(el().size(24.0, 24.0).shape(rune::Shape::new().stroke_svg(
            if key.starts_with("connect-demo") {
                "M12 3v18M3 12h18"
            } else {
                "M20 12a8 8 0 1 1-2.5-5.8M20 4v5h-5"
            },
            1.6,
            rune::LineCap::Round,
            if enabled { p.text } else { p.faint },
        )))
        .child(
            col()
                .gap(2.0)
                .child(text(title).font(theme::HEADING).color(if enabled {
                    p.text
                } else {
                    p.faint
                }))
                .child(text(line).font(theme::SMALL).color(p.muted)),
        );
    if enabled {
        b.hover_fill(p.faint.alpha(0.3)).on_press(run)
    } else {
        b
    }
}

/// The connected keyboard: its name, a small drawing and the connection controls.
fn connected(s: &State, p: &Palette, name: &str) -> El {
    let kb = s.ready();
    let layout = kb.and_then(|kb| kb.layout);
    let mut card = col()
        .w(400f32.min(crate::ui::room()))
        .min_h(346.0)
        .padding(24.0)
        .gap(6.0)
        .radius(14.0)
        .fill(p.faint.alpha(0.12))
        .border(2.0, p.good.alpha(0.7))
        .child(
            text(layout.map_or("Keyboard", |l| l.name))
                .font(theme::BIG)
                .color(p.text),
        )
        .child(
            text(kb.map_or(String::new(), |kb| {
                format!(
                    "{} / {} / {}",
                    kb.device.vendor, kb.device.model, kb.device.board
                )
            }))
            .font(theme::HEADING)
            .color(p.soft),
        )
        .child(
            text(name.to_owned())
                .key("link-line")
                .font(theme::SMALL)
                .color(p.muted),
        );
    card = card.child(match layout {
        Some(layout) => el().py(14.0).self_center().child(keyboard::keyboard(
            p,
            layout,
            (352.0 / layout.width).min(20.0),
            |_| Face::default(),
            |_: &mut State, _| {},
        )),
        None => el().grow(1.0),
    });
    card.child(
        row()
            .gap(10.0)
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
            )),
    )
}

fn add_keyboard(s: &State, p: &Palette) -> El {
    let (line, color) = match &s.link {
        Link::Idle if device::supported() => ("Start setting up your keyboard".to_string(), p.muted),
        Link::Idle => (
            "This build or browser cannot reach USB keyboards. Use Chrome or Edge on a secure page, or the Linux desktop build."
                .to_string(),
            p.warn,
        ),
        Link::Connecting => ("Connecting".to_string(), p.accent_soft),
        Link::Connected(_) => ("Disconnect first to use another keyboard".to_string(), p.muted),
        Link::Failed(why) => (why.clone(), p.bad),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (line, color) = if s.found.is_empty() {
        (line, color)
    } else {
        ("Choose which keyboard to use".to_string(), p.muted)
    };
    let open = s.port.is_open();
    let mut card = col()
        .w(400f32.min(crate::ui::room()))
        .min_h(346.0)
        .padding(24.0)
        .gap(8.0)
        .radius(14.0)
        .fill(p.faint.alpha(0.08))
        .child(text("Add keyboard").font(theme::BIG).color(p.text));
    let line = text(line).font(theme::HEADING).color(color).wrap().w_full();
    card = card.child(if open { line } else { line.key("link-line") });
    card = card.child(el().grow(1.0));
    #[cfg(not(target_arch = "wasm32"))]
    {
        card = card.children(s.found.iter().enumerate().map(|(i, found)| {
            let found = found.clone();
            action(
                p,
                &format!("connect-found/{i}"),
                &format!("Connect {}", found.name),
                &found.path.display().to_string(),
                !open,
                move |s: &mut State| s.connect_to(&found),
            )
        }));
    }
    card.child(action(
        p,
        "connect-keyboard",
        if cfg!(target_arch = "wasm32") {
            "Choose keyboard"
        } else {
            "Scan keyboards"
        },
        if cfg!(target_arch = "wasm32") {
            "The browser asks which keyboard to share"
        } else {
            "Check for connected keyboards"
        },
        !open && device::supported(),
        State::connect,
    ))
    .children(keyboards::ALL.iter().map(|board| {
        action(
            p,
            &if board == &keyboards::DYGMA_DEFY {
                "connect-demo".to_string()
            } else {
                format!("connect-demo/{}/{}", board.vendor, board.model)
            },
            &format!("Add virtual {}", board.name),
            "Use without keyboard",
            !open,
            move |s: &mut State| s.connect_virtual(board),
        )
    }))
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
    let mut top = row().gap(16.0).w_full().flex_wrap();
    if let Link::Connected(name) = &s.link {
        top = top.child(connected(s, p, name));
    }
    top = top.child(add_keyboard(s, p));
    let mut page = col().gap(16.0).child(top);
    if s.ready().is_some() {
        page = page.child(surface::card(p, "Keyboard", details(s, p)));
    }
    page = page
        .child(surface::note(
            p,
            "Edits apply at once and stay until the keyboard restarts. Save changes writes them to flash.",
        ))
        .child(surface::card(p, "Events", log(s, p)));
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(header(s, p, el()))
        .child(body(p, page))
}
