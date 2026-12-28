//! Home and the virtual keyboard picker.

use crate::app::{Link, State};
use crate::device;
use crate::ui::components::{battery, catalogue, controls, keyboard, surface};
use crate::ui::pages::body;
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

fn fact(p: &Palette, label: &str, value: impl Into<String>) -> El {
    let narrow = crate::ui::room() < 440.;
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

fn connected(p: &Palette, session: &State, width: f32, compact: bool) -> El {
    let kb = session.ready().unwrap();
    let id = session.id;
    let virtual_board = session.simulated();
    let key = |name: &str| format!("{name}/{id}");
    let label = kb.layout.map_or("Keyboard", |l| l.display_name);
    let layer = kb.active_layer.map_or_else(
        || "Unknown layer".into(),
        |l| format!("#{}  {}", l + 1, kb.layer_title(l)),
    );
    let mut card = col()
        .key(key("session"))
        .w(width)
        .padding(if compact { 12. } else { 16. })
        .gap(if compact { 8. } else { 12. })
        .radius(12.)
        .fill(p.card)
        .border(1., p.line)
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
                .children(
                    controls::firmware_badge(session, p, 24.).map(|(update, badge)| {
                        let title = format!("{label} · {update}");
                        el().key(key("session-update"))
                            .size(30., 30.)
                            .center()
                            .role("button")
                            .label(title.clone())
                            .help(title)
                            .focusable(true)
                            .hover_brightness(1.15)
                            .child(badge)
                            .on_press(move |s: &mut State| {
                                s.edit_session(id);
                                if s.id == id {
                                    s.go(crate::app::Page::Firmware);
                                }
                            })
                    }),
                )
                .child(
                    text(if virtual_board {
                        session.connection_label().to_owned()
                    } else {
                        format!("Host · {}", session.connection_label())
                    })
                    .font(theme::SMALL)
                    .color(if virtual_board { p.accent_soft } else { p.good }),
                ),
        );
    if let Some(layout) = kb.layout {
        if layout.experimental {
            card = card.child(controls::experimental(p).key(key("experimental")));
        }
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
    } else if session.focus_target().is_some() {
        format!("Neuron {}", kb.device.version)
    } else {
        kb.device.version.clone()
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
    .children(
        kb.battery_sides()
            .map(|sides| battery::cards(p, session, sides)),
    )
    .child(
        col().grow(1.).justify_end().child(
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
                .child(controls::outline(
                    p,
                    key("details"),
                    "Details",
                    true,
                    move |s| s.ui.details = Some(id),
                ))
                .child(controls::edit(p, key("edit-device"), move |s| {
                    s.edit_session(id)
                })),
        ),
    )
}

fn tools(s: &State, p: &Palette) -> El {
    if s.ui.choosing_virtual {
        return controls::outline(p, "virtual-back", "Back", true, |s| {
            if !catalogue::back(s) {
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
    let install = controls::outline(p, "nav/Firmware", "Install firmware", true, |s| {
        s.go(crate::app::Page::Firmware)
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
        return col()
            .w_full()
            .gap(8.)
            .children(connect)
            .child(pair(install, add));
    }
    row()
        .items_center()
        .gap(10.)
        .children(connect)
        .child(install)
        .child(add)
}

fn choices(s: &State, p: &Palette, height: f32) -> El {
    let compact = height < 760.;
    let choosing = s.ui.choosing_virtual;
    let narrow = crate::ui::narrow();
    let mut list = col().w_full().gap(12.);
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
    if !choosing {
        list = list.child(
            row()
                .flex_wrap()
                .gap(10.)
                .items_center()
                .children((crate::ui::room() >= 420.).then(|| surface::heading(p, "Theme")))
                .child(controls::appearance(s, p, if narrow { 148. } else { 172. }))
                .children(update_preference(s, p))
                .child(el().grow(1.))
                .children(controls::desktop_release(s, p))
                .child(project_links(p)),
        );
    }
    if choosing {
        return catalogue::choices(s, p, list, catalogue::Mode::Virtual);
    }
    if let Link::Failed(why) = &s.link {
        list = list.child(surface::note(p, why.clone()).color(p.bad));
    }
    let width = (crate::ui::room() - 2. * controls::GUTTER).min(960.);
    let mut extra = false;
    for session in s.manager.others.iter().filter(|other| other.is_reading()) {
        extra = true;
        list = list.child(surface::reading(p, session));
    }
    let total = s.sessions().count();
    let columns = if width >= 630. && total > 1 { 2 } else { 1 };
    let card_width = (width - 16. * (columns - 1) as f32) / columns as f32;
    if total > 0 {
        let grid = row().w_full().gap(16.).flex_wrap().children(
            s.sessions()
                .map(|session| connected(p, session, card_width, compact)),
        );
        list = list.child(grid);
    }
    for (i, found) in s.manager.found.iter().enumerate() {
        let session = std::iter::once(s)
            .chain(&s.manager.others)
            .find(|other| other.device.as_ref() == Some(found));
        if session.is_some_and(|other| other.ready().is_some() || other.is_reading()) {
            continue;
        }
        extra = true;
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
    if total > 0 || extra {
        return list;
    }
    list.child(welcome(p, width))
}

fn update_preference(s: &State, p: &Palette) -> Option<El> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, p);
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    firmware_installer::Package::hosted().then(|| {
        controls::check(
            p,
            "desktop-updates",
            "Check for app updates",
            s.manager.updates.enabled,
            true,
            State::toggle_updates,
        )
        .help(format!(
            "KeyHoarder {}. Check at startup and daily. Turn this off if your package manager handles updates.",
            keyboards::VERSION
        ))
    })
}

fn project_links(p: &Palette) -> El {
    let link = |key: &'static str, label: &'static str, url: &str, icon: El| {
        el().key(key)
            .size(36., 36.)
            .center()
            .radius(theme::RADIUS)
            .fill(p.card)
            .border(1., p.line)
            .hover_brightness(if p.dark { 1.25 } else { 0.94 })
            .label(label)
            .help(label)
            .focusable(true)
            .href(url)
            .child(icon)
    };
    let logo = |path: &str, width: f32, height: f32, ink| {
        el().size(height * width / 512., height)
            .shape(rune::Shape::new().fill_svg(path, ink).view_box(width, 512.))
    };
    row()
        .gap(6.)
        .child(link(
            "discord",
            "Discord",
            "https://discord.gg/Eu6tPhn8TH",
            logo(
                include_str!("../../../assets/icons/discord.path"),
                640.,
                18.,
                if p.dark {
                    rune::Color::srgb(0x97a1ff)
                } else {
                    rune::Color::srgb(0x5865f2)
                },
            ),
        ))
        .child(link(
            "github",
            "GitHub",
            "https://github.com/mbwilding/KeyHoarder",
            logo(
                include_str!("../../../assets/icons/github.path"),
                496.,
                20.,
                p.text,
            ),
        ))
}

fn welcome(p: &Palette, width: f32) -> El {
    let hint = if !device::supported() {
        "To connect a real keyboard, open this page in desktop Chrome or Edge over HTTPS. You can still try a virtual keyboard here."
    } else if cfg!(target_arch = "wasm32") {
        "Choose Install firmware for a first install. If your keyboard already runs KeyHoarder, plug it in and choose Connect USB."
    } else {
        "Plug in a keyboard running KeyHoarder, then choose Rescan. For a first install, choose Install firmware."
    };
    let stacked = width < 680.;
    let w = if stacked {
        (width - 52.).clamp(90., 300.)
    } else {
        width * 0.41
    };
    let board = &keyboards::DYGMA_DEFY;
    let preview = keyboard::thumbnail_with(p, board, [w, w * 0.44], |index| {
        let colour = board
            .keys
            .iter()
            .find(|key| board.index(key) == index)
            .and_then(|key| key.led)
            .map(|led| board.factory_color(usize::from(led)))
            .and_then(|entry| board.palette.get(usize::from(entry)).copied())
            .map(crate::app::colour::preview)
            .filter(|rgb| *rgb != [0; 3]);
        keyboard::Face {
            led: colour,
            ..Default::default()
        }
    });
    let message = col()
        .gap(12.)
        .child(
            text("Set up your keyboard")
                .font(theme::TITLE)
                .color(p.text)
                .wrap(),
        )
        .child(surface::note(
            p,
            "Remap keys, set up chords and preview lighting as you edit.",
        ))
        .child(surface::note(p, hint))
        .child(
            controls::primary(p, "try-defy", "Try a virtual Defy Wireless", true, |s| {
                s.add_virtual(&keyboards::DYGMA_DEFY)
            })
            .self_start(),
        );
    let card = if stacked {
        col().child(preview.self_center()).child(message)
    } else {
        row()
            .items_center()
            .child(message.grow(1.).shrink())
            .child(preview)
    };
    card.key("keyboard-empty")
        .w_full()
        .gap(if stacked { 12. } else { 32. })
        .padding(if stacked { 16. } else { 32. })
        .radius(12.)
        .fill(p.card)
        .border(1., p.line)
}

fn close_details(s: &mut State) {
    s.ui.details = None;
}

pub fn details(home: &State, p: &Palette, height: f32) -> Option<El> {
    let id = home.ui.details?;
    let s = home.manager.others.iter().find(|s| s.id == id)?;
    if s.is_reading() {
        return Some(surface::dialog(
            p,
            height,
            "Keyboard details",
            surface::reading(p, s),
            close_details,
        ));
    }
    let kb = s.ready()?;
    let d = &kb.device;
    let mut facts = col()
        .gap(8.)
        .children(
            kb.layout
                .filter(|l| l.experimental)
                .map(|_| controls::experimental(p)),
        )
        .child(fact(
            p,
            "Keyboard",
            kb.layout.map_or("Unknown model", |l| l.display_name),
        ))
        .child(fact(
            p,
            "Identity",
            format!("{} / {} / {}", d.vendor, d.model, d.board),
        ))
        .child(fact(p, "Host link", s.connection_label()))
        .child(fact(
            p,
            if s.focus_target().is_some() {
                "Neuron firmware"
            } else {
                "Firmware"
            },
            d.version.clone(),
        ))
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
            "KeyHoarder has no manifest for this model, so it shows the keys as a plain matrix.",
        ));
    }
    let actions = row()
        .gap(8.)
        .flex_wrap()
        .justify_end()
        .child(controls::outline(
            p,
            format!("reload/{id}"),
            "Read settings again",
            !s.loading && !s.saving && !s.discarding,
            move |s| s.route(id, State::reload),
        ))
        .child(controls::outline(
            p,
            "close-details",
            "Close",
            true,
            close_details,
        ));
    Some(surface::dialog(
        p,
        height,
        "Keyboard details",
        col().gap(16.).child(facts).child(actions),
        close_details,
    ))
}

pub fn view(s: &State, p: &Palette, height: f32) -> El {
    let page = col()
        .key("home")
        .w_full()
        .max_w(960.)
        .self_center()
        .py(12.)
        .child(choices(s, p, height));
    let centred = col().w_full().pl(controls::GUTTER).child(page);
    body(p, centred)
}
