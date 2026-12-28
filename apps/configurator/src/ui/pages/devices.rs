//! Home and the virtual keyboard picker.

use crate::app::{Link, State};
use crate::device;
use crate::i18n::{LANGUAGE, language_name};
use crate::ui::components::{battery, catalogue, controls, keyboard, select, surface};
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
    let label = kb
        .layout
        .map_or(tr!("manager.keyboard"), |l| l.display_name);
    let layer = kb.active_layer.map_or_else(
        || tr!("devices.unknown_layer").into(),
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
                        tr!(
                            "devices.host_connection",
                            connection = session.connection_label()
                        )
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
        tr!("devices.unsaved_changes").into()
    } else if virtual_board {
        tr!(
            "catalogue.count_keys",
            count = kb.layout.map_or(0, |l| l.keys.len())
        )
    } else if session.focus_target().is_some() {
        tr!("devices.neuron_version", version = kb.device.version)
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
                        tr!("devices.remove")
                    } else {
                        tr!("devices.disconnect")
                    },
                    !session.saving,
                    move |s| s.remove_session(id),
                ))
                .child(el().grow(1.))
                .child(controls::outline(
                    p,
                    key("details"),
                    tr!("devices.details"),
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
        return controls::outline(p, "virtual-back", tr!("devices.back"), true, |s| {
            if !catalogue::back(s) {
                s.ui.choosing_virtual = false;
            }
        });
    }
    let install: fn(&mut State) = |s| s.go(crate::app::Page::Firmware);
    let add = |s: &mut State| s.ui.choosing_virtual = true;
    #[cfg(target_arch = "wasm32")]
    {
        let usb = device::supported();
        let connect = usb.then(|| {
            controls::primary(
                p,
                "connect-keyboard",
                tr!("devices.connect_usb"),
                true,
                State::connect,
            )
        });
        let install = controls::outline(
            p,
            "nav/Firmware",
            tr!("devices.install_firmware"),
            true,
            install,
        );
        let add = controls::button(p, "add-virtual", tr!("devices.add_virtual"), true, !usb)
            .on_press(add);
        if crate::ui::narrow() {
            return col().w_full().gap(8.).children(connect).child(
                el().w_full()
                    .equal_columns(2)
                    .gap(8.)
                    .child(install.px(4.))
                    .child(add.px(4.)),
            );
        }
        row()
            .items_center()
            .gap(10.)
            .children(connect)
            .child(install)
            .child(add)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let settings = |s: &mut State| {
            s.ui.app_settings = true;
            s.overlay_displays(rune::displays());
            s.load_startup(false);
        };
        let compact = crate::ui::room() < 860.;
        let action = if compact {
            controls::tool
        } else {
            controls::outline
        };
        row()
            .items_center()
            .flex_wrap()
            .gap(if compact { 6. } else { 10. })
            .child(action(
                p,
                "nav/Firmware",
                tr!("devices.install_firmware"),
                true,
                install,
            ))
            .child(action(
                p,
                "add-virtual",
                tr!("devices.add_virtual"),
                true,
                add,
            ))
            .child(action(
                p,
                "app-settings",
                tr!("app.settings"),
                true,
                settings,
            ))
            .child(el().size(1., 24.).fill(p.line))
            .child(project_links(p))
    }
}

fn language(s: &State, p: &Palette, height: f32) -> El {
    let locale = LANGUAGE.info();
    let current =
        language_name(locale).map_or_else(|| locale.tag().to_ascii_uppercase(), str::to_owned);
    let open = s.ui.language_menu;
    let mut trigger = row()
        .key("language")
        .role("button")
        .has_popup(rune::HasPopup::Listbox)
        .expanded(open)
        .label(tr!("language.label"))
        .help(&current)
        .focusable(true)
        .h(36.)
        .px(9.)
        .gap(7.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.well)
        .border(1., if open { p.accent } else { p.line })
        .hover_fill(p.tool_hover)
        .child(controls::line_icon(
            p,
            "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M2 12h20M12 2Q3 12 12 22Q21 12 12 2",
            false,
        ))
        .on_press(|s: &mut State| s.ui.language_menu = !s.ui.language_menu);
    if crate::ui::room() >= 940. {
        trigger = trigger
            .child(text(current).font(theme::SMALL).color(p.text))
            .child(select::chevrons(p));
    }
    let menu = open.then(|| {
        let option = |id: &str, label: &str, choice| {
            controls::chip(
                p,
                format!("language/{id}"),
                label,
                s.manager.language == choice,
                true,
                move |s| s.set_language(choice),
            )
            .role("option")
            .w_full()
            .h(40.)
        };
        let mut rows = vec![option("auto", tr!("language.automatic"), None)];
        for (index, locale) in LANGUAGE.locales().iter().enumerate() {
            let code = locale.tag().to_ascii_uppercase();
            let label = match language_name(*locale) {
                Some(name) => format!("{name} ({code})"),
                None => code,
            };
            rows.push(option(locale.id(), &label, Some(index)));
        }
        let height = (height - 112.).clamp(84., 348.);
        let list = select::list(p, "language-list", height, rows)
            .role("listbox")
            .label(tr!("language.label"))
            .focus_group();
        select::menu(p, "language", 260.)
            .key("language-menu")
            .child(list)
    });
    select::dropdown(trigger, menu, |s| s.ui.language_menu = false)
}

fn choices(s: &State, p: &Palette, height: f32) -> El {
    let compact = height < 760.;
    let choosing = s.ui.choosing_virtual;
    let narrow = crate::ui::narrow();
    #[cfg(not(target_arch = "wasm32"))]
    if s.ui.app_settings {
        return settings(s, p);
    }
    let mut list = col().w_full().gap(12.);
    let stacked =
        !choosing && (crate::ui::room() < 360. || (cfg!(target_arch = "wasm32") && narrow));
    let heading = if stacked { col() } else { row().items_center() };
    let mut brand = row().items_center().gap(10.).grow(1.);
    if !choosing || crate::ui::room() >= 350. {
        brand = brand.child(crate::ui::components::nav::logo(p, 36., choosing));
    }
    if choosing || stacked || crate::ui::room() >= 510. {
        let title = if choosing {
            tr!("devices.virtual_keyboards")
        } else {
            "KeyHoarder"
        };
        let font = if choosing && narrow {
            theme::HEADING
        } else {
            theme::BIG
        };
        brand = brand.child(text(title).font(font).color(p.text));
    }
    if !choosing {
        if stacked {
            brand = brand.child(el().grow(1.));
        }
        brand = brand.child(language(s, p, height));
    }
    list = list.child(heading.w_full().gap(12.).child(brand).child(tools(s, p)));
    #[cfg(target_arch = "wasm32")]
    if !choosing {
        list = list.child(
            row()
                .flex_wrap()
                .gap(10.)
                .items_center()
                .child(home_preferences(s, p))
                .child(el().grow(1.))
                .children(controls::desktop_release(s, p))
                .child(project_links(p)),
        );
    }
    if choosing {
        return catalogue::choices(s, p, list, catalogue::Mode::Virtual);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(update) = controls::desktop_release(s, p) {
        list = list.child(update);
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
            tr!("devices.connect"),
            move |s| s.open_found(&found, true),
        ));
    }
    if total == 0 && !extra {
        list = list.child(welcome(p, width));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let info = surface::note(p, tr!("devices.see_your_active_layer_and_held_keys"));
        list = list.child(surface::card(p, tr!("overlay.overlay"), info));
    }
    list
}

#[cfg(target_arch = "wasm32")]
fn home_preferences(s: &State, p: &Palette) -> El {
    row()
        .gap(10.)
        .items_center()
        .children((crate::ui::room() >= 420.).then(|| surface::heading(p, tr!("actions.theme"))))
        .child(controls::appearance(
            s,
            p,
            if crate::ui::narrow() { 148. } else { 172. },
        ))
}

#[cfg(not(target_arch = "wasm32"))]
fn settings(s: &State, p: &Palette) -> El {
    let title = row()
        .w_full()
        .items_center()
        .gap(12.)
        .child(controls::outline(
            p,
            "settings-back",
            tr!("devices.back"),
            true,
            State::go_home,
        ))
        .child(text(tr!("app.settings")).font(theme::BIG).color(p.text));
    let theme = row()
        .items_center()
        .gap(12.)
        .child(surface::setting_name(
            p,
            tr!("actions.theme"),
            tr!("devices.follow_the_system_appearance_or_choose_a"),
            p.text,
        ))
        .child(controls::appearance(s, p, 148.));
    let editor = controls::check(
        p,
        "open-single-keyboard",
        tr!("devices.open_editor_for_one_keyboard"),
        tr!("devices.open_the_layout_automatically_when_only_one"),
        s.manager.startup.open_editor,
        true,
        State::toggle_open_editor,
    );
    let general = row()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(16.)
        .child(theme)
        .child(editor)
        .children(update_preference(s, p))
        .children(controls::desktop_release(s, p));
    let hide = controls::outline(
        p,
        "overlay/tray",
        tr!("devices.hide_to_tray"),
        true,
        State::hide_to_tray,
    );
    let startup = col()
        .gap(10.)
        .child(
            row()
                .w_full()
                .items_center()
                .flex_wrap()
                .gap(10.)
                .children(startup_preferences(s, p))
                .child(controls::check(
                    p,
                    "close-to-tray",
                    tr!("devices.close_to_tray"),
                    tr!("devices.keep_keyhoarder_running_when_you_close_the"),
                    s.manager.startup.close_to_tray,
                    true,
                    State::toggle_close_to_tray,
                ))
                .child(el().grow(1.))
                .child(hide),
        )
        .child(surface::note(
            p,
            tr!("devices.use_start_in_tray_to_start_hidden"),
        ));
    col()
        .w_full()
        .gap(16.)
        .child(title)
        .child(surface::card(p, tr!("devices.general"), general))
        .child(surface::card(p, tr!("devices.startup_and_tray"), startup))
        .child(crate::ui::overlay::settings(s, p))
}

#[cfg(not(target_arch = "wasm32"))]
fn startup_preferences(s: &State, p: &Palette) -> Option<El> {
    use rune::LoginItemStatus as Status;
    let startup = &s.manager.startup;
    let status = startup.status?;
    let enabled = status.is_enabled();
    let (available, hint) = match status {
        Status::Unsupported | Status::NotFound => {
            (false, tr!("devices.start_at_login_is_unavailable_on_this"))
        }
        Status::RequiresApproval => (
            false,
            tr!("devices.allow_keyhoarder_in_your_system_startup_settings"),
        ),
        _ => (true, tr!("devices.open_keyhoarder_when_you_sign_in_to")),
    };
    let choices = if crate::ui::room() < 340. {
        col().w_full()
    } else {
        row().items_center().flex_wrap()
    };
    Some(
        choices
            .gap(10.)
            .child(controls::check(
                p,
                "start-at-login",
                tr!("devices.start_at_login"),
                hint,
                enabled,
                available && !startup.busy,
                State::toggle_login,
            ))
            .child(controls::check(
                p,
                "login-tray",
                tr!("devices.start_in_tray"),
                tr!("devices.enable_start_at_login_to_launch_with"),
                enabled && startup.tray,
                enabled && !startup.busy,
                State::toggle_login_tray,
            )),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn update_preference(s: &State, p: &Palette) -> Option<El> {
    firmware_installer::Package::hosted().then(|| {
        controls::check(
            p,
            "desktop-updates",
            tr!("devices.check_for_app_updates"),
            &tr!("devices.updates_help", version = keyboards::VERSION),
            s.manager.updates.enabled,
            true,
            State::toggle_updates,
        )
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
        tr!("devices.to_connect_a_real_keyboard_open_this")
    } else if cfg!(target_arch = "wasm32") {
        tr!("devices.choose_install_firmware_for_a_first_install")
    } else {
        tr!("devices.plug_in_a_keyboard_running_keyhoarder_to")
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
            text(tr!("devices.set_up_your_keyboard"))
                .font(theme::TITLE)
                .color(p.text)
                .wrap(),
        )
        .child(surface::note(
            p,
            tr!("devices.remap_keys_build_layers_record_macros_and"),
        ))
        .child(surface::note(p, hint))
        .child(
            controls::primary(
                p,
                "try-defy",
                tr!("devices.try_a_virtual_defy_wireless"),
                true,
                |s| s.add_virtual(&keyboards::DYGMA_DEFY),
            )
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
            tr!("devices.keyboard_details"),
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
            tr!("manager.keyboard"),
            kb.layout
                .map_or(tr!("devices.unknown_model"), |l| l.display_name),
        ))
        .child(fact(
            p,
            tr!("devices.identity"),
            format!("{} / {} / {}", d.vendor, d.model, d.board),
        ))
        .child(fact(p, tr!("devices.host_link"), s.connection_label()))
        .child(fact(
            p,
            if s.focus_target().is_some() {
                tr!("devices.neuron_firmware")
            } else {
                tr!("devices.firmware")
            },
            d.version.clone(),
        ))
        .child(fact(p, tr!("devices.protocol"), d.protocol.to_string()))
        .child(fact(
            p,
            tr!("devices.matrix"),
            tr!(
                "devices.rows_rows_columns_columns_layers_layers",
                rows = d.rows,
                columns = d.columns,
                layers = d.layers
            ),
        ))
        .child(fact(
            p,
            tr!("devices.settings_store"),
            kb.save
                .map_or(tr!("manager.unknown").into(), |state| format!("{state:?}")),
        ))
        .child(fact(
            p,
            tr!("devices.active_layer"),
            kb.active_layer
                .map_or(tr!("manager.unknown").into(), |l| kb.layer_title(l)),
        ));
    if kb.layout.is_none() {
        facts = facts.child(surface::note(
            p,
            tr!("devices.keyhoarder_has_no_manifest_for_this_model"),
        ));
    }
    let actions = row()
        .gap(8.)
        .flex_wrap()
        .justify_end()
        .child(controls::outline(
            p,
            format!("reload/{id}"),
            tr!("devices.read_settings_again"),
            !s.loading && !s.saving && !s.discarding,
            move |s| s.route(id, State::reload),
        ))
        .child(controls::outline(
            p,
            "close-details",
            tr!("ui.close"),
            true,
            close_details,
        ));
    Some(surface::dialog(
        p,
        height,
        tr!("devices.keyboard_details"),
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
