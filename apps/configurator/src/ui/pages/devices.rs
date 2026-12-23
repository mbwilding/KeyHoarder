//! Keyboard Manager: connect, see what is connected and its state.

use crate::app::{Link, State};
use crate::device;
use crate::ui::components::{Icon, battery::Gauge, controls, keyboard, surface};
use crate::ui::pages::body;
use crate::ui::theme::{self, Palette};
use config_protocol::Side;
use rune::{El, col, el, row, text};

fn fact(p: &Palette, label: &str, value: impl Into<String>) -> El {
    let narrow = crate::ui::narrow();
    (if narrow { col() } else { row() })
        .gap(if narrow { 3. } else { 12. })
        .child(
            el().w(110.0)
                .child(text(label).font(theme::SMALL).color(p.muted)),
        )
        .child(
            text(value.into())
                .font(theme::BODY)
                .color(p.text)
                .wrap()
                .shrink(),
        )
}

pub fn battery_cards(p: &Palette, sides: &[Side]) -> El {
    let names: &[&str] = if sides.len() == 1 {
        &["Keyboard"]
    } else {
        &["Left half", "Right half"]
    };
    row().gap(12.0).w_full().children(
        names
            .iter()
            .zip(sides)
            .map(|(name, reading)| side(p, name, reading)),
    )
}

fn side(p: &Palette, name: &str, side: &Side) -> El {
    let state = if side.connected {
        "Connected"
    } else {
        "Not connected"
    };
    let battery = Gauge::new(p, side);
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
        .child(
            row()
                .items_center()
                .gap(6.)
                .child(battery.icon())
                .child(text(battery.label()).font(theme::SMALL).color(p.soft)),
        )
}

fn connected(s: &State, p: &Palette, session: &State, width: f32, compact: bool) -> El {
    let kb = session.ready().unwrap();
    let id = session.id;
    let current = id == s.id;
    let virtual_board = matches!(session.port, device::Port::Sim(_));
    let key = |name: &str| {
        if current {
            name.to_string()
        } else {
            format!("{name}/{id}")
        }
    };
    let label = kb.layout.map_or("Keyboard", |l| l.name);
    let layer = kb.active_layer.map_or_else(
        || "Unknown layer".into(),
        |l| format!("#{}  {}", l + 1, kb.layer_title(l)),
    );
    let link = if virtual_board {
        "Virtual".into()
    } else {
        session
            .device
            .as_ref()
            .map_or_else(|| "USB".into(), device::Found::description)
    };
    let mut card = col()
        .key(key("session"))
        .w(width)
        .padding(if compact { 12. } else { 16. })
        .gap(if compact { 8. } else { 12. })
        .radius(12.)
        .fill(p.card)
        .border(1., if current { p.accent } else { p.line })
        .child(
            row()
                .items_center()
                .gap(8.)
                .child(
                    text(label)
                        .font(if width < 360. {
                            theme::HEADING
                        } else {
                            theme::TITLE
                        })
                        .color(p.text)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                )
                .children(session.available_update().map(|version| {
                    let title = format!("Update {label} to firmware {version}");
                    el().key(key("session-update"))
                        .size(30., 30.)
                        .center()
                        .role("button")
                        .label(title.clone())
                        .help(title)
                        .focusable(true)
                        .hover_brightness(1.15)
                        .child(controls::update_badge(p, 24.))
                        .on_press(move |s: &mut State| {
                            s.edit_session(id);
                            if s.id == id {
                                s.go(crate::app::Page::Firmware);
                            }
                        })
                }))
                .child(
                    text(if virtual_board { "Virtual" } else { "USB" })
                        .font(theme::SMALL)
                        .color(if virtual_board { p.accent_soft } else { p.good }),
                ),
        );
    if let Some(layout) = kb.layout {
        let w = (width - 52.).min(if compact { 215. } else { 340. });
        card = card.child(
            el().key(key("home-preview"))
                .w_full()
                .h((w * 0.48).max(90.))
                .center()
                .fill(p.well)
                .radius(theme::RADIUS)
                .child(keyboard::thumbnail(p, layout, [w, w * 0.44], Some(kb))),
        );
    }
    let sub = if kb.dirty {
        "Unsaved changes".into()
    } else if virtual_board {
        format!("{} keys", kb.layout.map_or(0, |l| l.keys.len()))
    } else {
        link
    };
    card.child(
        row()
            .items_center()
            .gap(6.)
            .child(
                text(layer)
                    .key(key("preview-layer"))
                    .font(theme::STRONG)
                    .color(p.soft)
                    .grow(1.)
                    .shrink()
                    .truncate(),
            )
            .child(
                text(sub)
                    .key(key("link-line"))
                    .font(theme::SMALL)
                    .color(if kb.dirty { p.warn } else { p.muted }),
            ),
    )
    .child(
        row()
            .gap(6.)
            .items_center()
            .flex_wrap()
            .child(controls::danger(
                p,
                key("disconnect"),
                if virtual_board {
                    "Remove"
                } else {
                    "Disconnect"
                },
                !session.saving,
                move |s| s.remove_session(id),
            ))
            .child(el().grow(1.))
            .child(controls::edit(p, key("edit-device"), move |s| {
                s.edit_session(id)
            })),
    )
}

pub fn tools(s: &State, p: &Palette) -> El {
    if s.ui.choosing_virtual {
        return controls::outline(p, "virtual-back", "Back", true, |s| {
            s.ui.virtual_search = rune::TextEdit::new("");
            if s.ui.virtual_brand.take().is_none() {
                s.ui.choosing_virtual = false;
            }
        });
    }
    let usb = device::supported();
    let connect = usb.then(|| {
        controls::primary(
            p,
            "connect-keyboard",
            if cfg!(target_arch = "wasm32") {
                "Connect USB"
            } else {
                "Rescan"
            },
            true,
            State::connect,
        )
    });
    let install = s.ready().is_none().then(|| {
        controls::outline(p, "nav/Firmware", "Install firmware", true, |s| {
            s.go(crate::app::Page::Firmware)
        })
    });
    let add = controls::button(p, "add-virtual", "Add virtual", true, !usb)
        .on_press(|s: &mut State| s.ui.choosing_virtual = true);
    if crate::ui::narrow() {
        let pair = |first: El, add: El| {
            el().w_full()
                .equal_columns(2)
                .gap(8.)
                .child(first.px(4.))
                .child(add.px(4.))
        };
        return match (connect, install) {
            (connect, Some(install)) => col()
                .w_full()
                .gap(8.)
                .children(connect)
                .child(pair(install, add)),
            (Some(connect), None) => pair(connect, add),
            _ => add.w_full(),
        };
    }
    row()
        .items_center()
        .gap(10.)
        .children(connect)
        .children(install)
        .child(add)
}

fn virtual_choices(s: &State, p: &Palette, list: El) -> El {
    let vendor = s.ui.virtual_brand;
    let query = s.ui.virtual_search.text.trim().to_lowercase();
    let search = controls::field(
        p,
        "virtual-search",
        if vendor.is_some() {
            "Search models"
        } else {
            "Search brands or models"
        },
        &s.ui.virtual_search,
        (crate::ui::room() - 2. * controls::GUTTER).min(960.),
        |s| &mut s.ui.virtual_search,
        |_| {},
    );
    let mut list = list.child(if crate::ui::narrow() {
        search.h(42.)
    } else {
        search
    });
    if vendor.is_none() && query.is_empty() {
        list = list.child(text("Choose a brand").font(theme::STRONG).color(p.soft));
        for models in keyboards::ALL.chunk_by(|a, b| a.vendor == b.vendor) {
            let first = &models[0];
            let names = models
                .iter()
                .take(3)
                .map(|b| b.name.strip_prefix(b.brand).unwrap_or(b.name).trim_start())
                .collect::<Vec<_>>()
                .join(", ");
            let count = models.len();
            let button = if count == 1 {
                "1 model".into()
            } else {
                format!("{count} models")
            };
            list = list.child(surface::keyboard_entry(
                p,
                &format!("brand/{}", first.vendor),
                Some(first),
                first.brand,
                &names,
                &button,
                move |s| s.ui.virtual_brand = Some(first.vendor),
            ));
        }
        return list;
    }
    let mut found = false;
    for board in keyboards::ALL {
        if vendor.is_some_and(|v| v != board.vendor) {
            continue;
        }
        let terms = format!(
            "{} {} {} {}",
            board.vendor, board.brand, board.name, board.model
        )
        .to_lowercase();
        if !query.split_whitespace().all(|word| terms.contains(word)) {
            continue;
        }
        if !found {
            let title = if vendor.is_some() {
                format!("{} models", board.brand)
            } else {
                "Search results".into()
            };
            list = list.child(text(title).font(theme::STRONG).color(p.soft));
        }
        found = true;
        list = list.child(surface::keyboard_entry(
            p,
            &format!("virtual/{}/{}", board.vendor, board.model),
            Some(board),
            board.name,
            &format!("{} keys", board.keys.len()),
            "Add",
            move |s| s.add_virtual(board),
        ));
    }
    if found {
        list
    } else {
        list.child(surface::note(p, "No matching keyboards.").key("virtual-empty"))
    }
}

fn choices(s: &State, p: &Palette, height: f32) -> El {
    let compact = height < 760.;
    let choosing = s.ui.choosing_virtual;
    let narrow = crate::ui::narrow();
    let mut list = col().w_full().gap(12.);
    if s.ready().is_none() {
        let heading = if narrow && !choosing {
            col()
        } else {
            row().items_center()
        };
        list = list.child(
            heading
                .w_full()
                .gap(12.)
                .child(
                    row()
                        .items_center()
                        .gap(10.)
                        .grow(1.)
                        .children(
                            (!choosing || crate::ui::room() >= 350.)
                                .then(|| crate::ui::components::nav::logo(p, 36., choosing)),
                        )
                        .child(
                            text(if choosing {
                                "Virtual keyboards"
                            } else {
                                "KeyHoarder"
                            })
                            .font(if choosing && narrow {
                                theme::HEADING
                            } else {
                                theme::BIG
                            })
                            .color(p.text),
                        ),
                )
                .child(tools(s, p)),
        );
    } else if narrow {
        list = list.child(tools(s, p));
    }
    if s.ready().is_none() && !choosing {
        let theme_row = if narrow {
            row().justify_between()
        } else {
            row()
        };
        list = list.child(
            theme_row
                .gap(10.)
                .items_center()
                .child(surface::heading(p, "Theme"))
                .child(controls::appearance(s, p, 172.)),
        );
    }
    if choosing {
        return virtual_choices(s, p, list);
    }
    if let Link::Failed(why) = &s.link {
        list = list.child(surface::note(p, why.clone()).color(p.bad));
    }
    let width = (crate::ui::room() - 2. * controls::GUTTER).min(960.);
    let total = s.sessions().count();
    let columns = if width >= 630. && total > 1 { 2 } else { 1 };
    let card_width = (width - 16. * (columns - 1) as f32) / columns as f32;
    if total > 0 {
        if total == 1 && width >= 860. && s.ready().is_some() {
            list = list.child(
                row()
                    .w_full()
                    .gap(16.)
                    .child(connected(s, p, s, 380., false))
                    .child(
                        col()
                            .grow(1.)
                            .shrink()
                            .child(details(s, p, "Keyboard details", false)),
                    ),
            );
        } else {
            let grid = row().w_full().gap(16.).flex_wrap().children(
                s.sessions()
                    .map(|session| connected(s, p, session, card_width, compact)),
            );
            list = list.child(grid);
        }
    }
    let mut extra = false;
    for (i, found) in s.manager.found.iter().enumerate() {
        let session = std::iter::once(s)
            .chain(&s.manager.others)
            .find(|other| other.device.as_ref() == Some(found));
        if session.is_some_and(|other| other.ready().is_some()) {
            continue;
        }
        extra = true;
        if session.is_some_and(|other| matches!(other.link, Link::Connecting)) {
            list = list.child(surface::note(p, format!("Reading {}…", found.name)));
            continue;
        }
        let hint = match session.map(|other| &other.link) {
            Some(Link::Failed(why)) => why.clone(),
            _ => found.description(),
        };
        let found = found.clone();
        let board = found.id.and_then(keyboards::find_usb);
        let title = found.name.clone();
        list = list.child(surface::keyboard_entry(
            p,
            &format!("connect-found/{i}"),
            board,
            &title,
            &hint,
            "Connect",
            move |s| s.open_found(&found, true),
        ));
    }
    if s.ready().is_some() && (total > 1 || width < 860.) {
        list = list.child(details(s, p, "Selected keyboard", width >= 630.));
    }
    if total > 0 || extra {
        return list;
    }
    let (title, hint) = if !device::supported() {
        (
            "USB unavailable",
            "Try a virtual keyboard here. For USB, open this page in desktop Chrome or Edge over HTTPS.",
        )
    } else if cfg!(target_arch = "wasm32") {
        (
            "Connect a keyboard",
            "Plug in your keyboard, then choose Connect USB. If it still has its original firmware, choose Install firmware first.",
        )
    } else {
        (
            "No keyboards found",
            "Plug in a keyboard and rescan, or add a virtual keyboard.",
        )
    };
    list.child(surface::empty(p, Icon::Keyboard, title, hint).key("keyboard-empty"))
}

fn details(s: &State, p: &Palette, title: &str, split: bool) -> El {
    let Some(kb) = s.ready() else {
        return surface::note(p, "Nothing connected.");
    };
    let d = &kb.device;
    let first = col()
        .gap(8.)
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
        .child(fact(p, "Protocol", d.protocol.to_string()));
    let second = col()
        .gap(8.)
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
    let mut facts = if split {
        col().gap(8.).child(
            row()
                .gap(18.)
                .child(first.flex_basis(0.).grow(1.))
                .child(second.flex_basis(0.).grow(1.)),
        )
    } else {
        col().gap(8.).child(first).child(second)
    };
    if kb.layout.is_none() {
        facts = facts.child(surface::note(
            p,
            "KeyHoarder has no manifest for this model, so it shows the keys as a plain matrix.",
        ));
    }
    if let Some(sides) = kb.battery_sides() {
        facts = facts.child(battery_cards(p, sides).pt(6.0));
    }
    let header = if crate::ui::narrow() {
        col()
    } else {
        row().items_center().justify_between()
    };
    let heading = header
        .gap(8.)
        .child(
            row()
                .items_center()
                .gap(8.)
                .child(Icon::Keyboard.badge(p, 28.))
                .child(text(title).font(theme::HEADING).color(p.soft)),
        )
        .child(controls::outline(
            p,
            "reload",
            "Read settings again",
            !s.loading,
            State::reload,
        ));
    surface::card(p, "", col().gap(10.).child(heading).child(facts))
}

pub fn view(s: &State, p: &Palette, height: f32) -> El {
    let page = col()
        .key("keyboard-manager")
        .w_full()
        .max_w(960.)
        .self_center()
        .py(if s.ready().is_some() { 0. } else { 12. })
        .child(choices(s, p, height));
    let centred = col().w_full().pl(controls::GUTTER).child(page);
    if s.ready().is_some() {
        super::scrolling(p, "page-body", centred)
    } else {
        body(p, centred)
    }
}
