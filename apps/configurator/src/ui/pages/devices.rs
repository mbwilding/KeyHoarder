//! Keyboard selection, connection and setup.

use crate::app::{Link, State};
use crate::device;
use crate::i18n::{LANGUAGE, language_name};
use crate::ui::components::{
    Icon, battery, catalogue,
    controls::{self, Scroll},
    keyboard, nav, select, surface,
};
use crate::ui::pages::body;
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

const SPACING: f32 = 12.;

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

fn option(p: &Palette, session: &State, current: bool, width: f32) -> El {
    let kb = session.ready().unwrap();
    let id = session.id;
    let key = |name: &str| format!("{name}/{id}");
    let name = kb
        .layout
        .map_or(tr!("manager.keyboard"), |l| l.display_name);
    let layer = kb.active_layer.map_or_else(
        || tr!("devices.unknown_layer").into(),
        |l| format!("#{}  {}", l + 1, kb.layer_title(l)),
    );
    let host = if session.simulated() {
        session.connection_label().to_owned()
    } else {
        tr!(
            "devices.host_connection",
            connection = session.connection_label()
        )
    };
    let ink = if current { p.on_selected } else { p.text };
    let muted = if current { ink } else { p.soft };
    let preview = (width - 280.).clamp(62., 112.);
    let mut info = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(4.)
        .child(text(name).font(theme::STRONG).color(ink).wrap())
        .child(
            text(format!("{host} · {layer}"))
                .key(key("preview-layer"))
                .font(theme::SMALL)
                .color(muted)
                .truncate(),
        );
    if kb.dirty {
        info = info.child(
            text(tr!("devices.unsaved_changes"))
                .font(theme::SMALL)
                .color(if current { ink } else { p.warn })
                .truncate(),
        );
    }
    if let Some(sides) = kb.battery_sides() {
        let mut readings = row().gap(6.).items_center();
        for (index, side) in sides.iter().enumerate() {
            let gauge = battery::Gauge::new(p, kb.layout, side);
            let label = gauge.label();
            let hint = gauge.hint(
                session,
                index,
                format!("{} · {label}", battery::status(side, session.simulated())),
            );
            readings = readings.child(
                row()
                    .gap(4.)
                    .items_center()
                    .shrink()
                    .help(hint)
                    .child(gauge.icon())
                    .child(
                        text(label)
                            .font(theme::SMALL)
                            .color(muted)
                            .shrink()
                            .truncate(),
                    ),
            );
        }
        info = info.child(readings);
    }
    if kb.layout.is_some_and(|b| b.experimental) {
        info = info.child(controls::experimental(p).key(key("experimental")));
    } else if !session.simulated() && kb.battery_sides().is_none() && !kb.dirty {
        info = info.child(
            text(kb.device.version.clone())
                .font(theme::SMALL)
                .color(muted)
                .truncate(),
        );
    }
    let option = row()
        .key(key("switch"))
        .role("option")
        .label(session.session_name())
        .help(session.device.as_ref().map_or_else(
            || tr!("nav.virtual_keyboard").to_owned(),
            device::Found::description,
        ))
        .focusable(true)
        .w_full()
        .padding(8.)
        .pr(50.)
        .gap(if width < 360. { 7. } else { 10. })
        .items_center()
        .radius(theme::RADIUS)
        .fill(if current { p.selected } else { p.raised })
        .hover_fill(p.option_hover(current))
        .press_brightness(0.87)
        .press_scale(0.985)
        .children(kb.layout.map(|layout| {
            el().size(preview, 54.)
                .center()
                .radius(6.)
                .fill(p.well)
                .child(
                    keyboard::thumbnail(p, layout, [preview - 8., 46.], Some(kb))
                        .key(key("keyboard-preview")),
                )
        }))
        .child(info)
        .children((current && width >= 360.).then(|| Icon::Check.draw(ink, 16.)))
        .on_press(move |s: &mut State| s.edit_session(id));
    let action = |name: &str, title: &str, image: El| {
        el().key(key(name))
            .role("button")
            .label(title)
            .help(title)
            .focusable(true)
            .size(40., 40.)
            .center()
            .radius(theme::RADIUS)
            .hover_fill(ink.alpha(0.14))
            .press_fill(ink.alpha(0.24))
            .press_scale(0.92)
            .child(image)
    };
    let details = action(
        "details",
        tr!("devices.details"),
        Icon::Info.draw(muted, 20.),
    )
    .on_press(move |s: &mut State| {
        s.close_menus();
        s.ui.details = Some(id);
    });
    let update = controls::firmware_badge(session, p, 20.).map(|(title, badge)| {
        action("session-update", &title, badge).on_press(move |s: &mut State| {
            s.edit_session(id);
            if s.id == id {
                s.go(crate::app::Page::Firmware);
            }
        })
    });
    let has_update = update.is_some();
    let actions = col().justify_center().children(update).child(details);
    el().w_full()
        .child(option.min_h(if has_update { 84. } else { 72. }))
        .child(actions.pin(None, Some(0.), Some(5.), Some(0.)))
}

pub fn menu(s: &State, p: &Palette, height: f32, compact: bool) -> El {
    let width = crate::ui::room().min(420.);
    let mut list = col().key("keyboard-list").gap(4.).children(
        s.sessions()
            .map(|session| option(p, session, session.id == s.id, width)),
    );
    list = connections(s, p, list, true).0;
    let mut tools = col().gap(6.);
    #[cfg(not(desktop))]
    if device::supported() {
        tools = tools.child(connect(s, p, true));
    }
    let mut actions = el()
        .w_full()
        .equal_columns(if cfg!(target_os = "android") { 1 } else { 2 })
        .gap(6.)
        .child(
            controls::outline(
                p,
                "add-virtual",
                tr!("devices.add_virtual"),
                true,
                State::choose_virtual,
            )
            .px(4.),
        );
    if !cfg!(target_os = "android") {
        actions = actions.child(
            controls::outline(
                p,
                "install-firmware",
                tr!("devices.install_firmware"),
                true,
                State::show_installer,
            )
            .px(4.),
        );
    }
    tools = tools.child(actions);
    if compact {
        let panels = crate::app::AppPanel::ALL
            .map(|panel| panel.update_badge(s, p, panel.button(p, false).px(4.)));
        tools = tools.child(
            el().w_full()
                .equal_columns(panels.len())
                .gap(6.)
                .children(panels),
        );
    }
    select::menu(p, "keyboard-select", width)
        .key("keyboard-menu")
        .max_h((height - 74.).clamp(132., 540.))
        .gap(8.)
        .child(list.shrink().min_h(0.).vertical(p))
        .child(el().w_full().h(1.).fill(p.line))
        .child(tools)
}

#[cfg(not(desktop))]
fn connect(s: &State, p: &Palette, in_menu: bool) -> El {
    #[cfg(target_os = "android")]
    let (hid, ble, wired) = (true, true, "USB");
    #[cfg(target_arch = "wasm32")]
    let (hid, ble, wired) = (
        device::web::supported(),
        device::web::bluetooth_supported(),
        tr!("devices.hid"),
    );
    let mut trigger = controls::primary(
        p,
        "connect-keyboard",
        tr!("devices.connect"),
        true,
        move |s| {
            if hid && ble {
                s.manager.connect_menu = !s.manager.connect_menu;
            } else {
                s.choose_connection(ble);
            }
        },
    );
    let wide = in_menu || crate::ui::narrow();
    if wide {
        trigger = trigger.w_full();
    }
    let options = s.manager.connect_menu.then(|| {
        let list = if in_menu {
            col().w_full()
        } else {
            select::menu(p, "connect-keyboard", 260.)
        };
        list.key("connect-options")
            .gap(6.)
            .child(controls::outline(p, "connect-hid", wired, true, |s| {
                s.choose_connection(false)
            }))
            .child(controls::outline(
                p,
                "connect-ble",
                tr!("special.bluetooth"),
                true,
                |s| s.choose_connection(true),
            ))
    });
    if in_menu {
        col().gap(6.).child(trigger).children(options)
    } else {
        let picker = select::dropdown(trigger, options, |s| s.manager.connect_menu = false);
        if wide { picker.w_full() } else { picker }
    }
}

fn tools(s: &State, p: &Palette) -> El {
    if s.ui.choosing_virtual {
        return controls::outline(p, "virtual-back", tr!("devices.back"), true, |s| {
            if !catalogue::back(s) {
                s.ui.choosing_virtual = false;
                s.select_ready();
            }
        });
    }
    #[cfg(not(desktop))]
    {
        if device::supported() {
            connect(s, p, false)
        } else {
            el()
        }
    }
    #[cfg(desktop)]
    {
        use crate::app::AppPanel;
        let compact = crate::ui::room() < 860.;
        row()
            .items_center()
            .flex_wrap()
            .gap(6.)
            .children(AppPanel::ALL.map(|panel| panel.button(p, compact)))
            .child(el().size(1., 24.).fill(p.line))
            .child(project_links(p))
    }
}

pub(crate) fn language(s: &State, p: &Palette, height: f32) -> El {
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
        .press_scale(0.96)
        .press_brightness(0.88)
        .child(controls::line_icon(
            p,
            "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M2 12h20M12 2Q3 12 12 22Q21 12 12 2",
            false,
        ))
        .on_press(|s: &mut State| s.ui.language_menu = !s.ui.language_menu);
    if crate::ui::room() >= 940. || (s.ui.panel.is_some() && crate::ui::room() >= 520.) {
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
        let height = if s.ui.panel.is_some() {
            height * 0.5 - 60.
        } else {
            height - 112.
        }
        .clamp(84., 348.);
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
    let choosing = s.ui.choosing_virtual;
    let narrow = crate::ui::narrow();
    let mut list = col().w_full().gap(SPACING);
    let stacked = !choosing && (crate::ui::room() < 360. || (cfg!(not(desktop)) && narrow));
    let heading = if stacked {
        col()
    } else {
        row().items_center().flex_wrap()
    };
    let mut brand = row()
        .h(crate::ui::HEADER_ROW)
        .items_center()
        .gap(10.)
        .grow(1.);
    if !choosing || crate::ui::room() >= 350. {
        brand = brand.child(nav::logo(p, nav::LOGO));
    }
    if choosing || stacked || crate::ui::room() >= 510. {
        let title = if choosing {
            tr!("devices.virtual_keyboards")
        } else {
            crate::brand::NAME
        };
        let font = if choosing && narrow {
            theme::HEADING
        } else if cfg!(not(desktop)) && crate::ui::room() < 320. {
            theme::TITLE
        } else {
            theme::BIG
        };
        brand = brand.child(text(title).font(font).color(p.text));
    }
    if !choosing {
        if stacked {
            brand = brand.child(el().grow(1.));
        }
        if s.ui.panel.is_none() {
            brand = brand.child(language(s, p, height));
        }
        #[cfg(target_arch = "wasm32")]
        {
            brand = brand
                .children((!stacked).then(|| el().grow(1.)))
                .child(controls::desktop_download(s, p, crate::ui::room() < 440.));
        }
    }
    list = list.child(
        heading
            .w_full()
            .gap(SPACING)
            .child(brand)
            .child(tools(s, p)),
    );
    #[cfg(not(desktop))]
    if !choosing {
        list = list.child(
            row()
                .flex_wrap()
                .gap(10.)
                .items_center()
                .child(appearance(s, p))
                .child(el().grow(1.))
                .child(project_links(p)),
        );
    }
    if choosing {
        return catalogue::choices(s, p, list, catalogue::Mode::Virtual);
    }
    #[cfg(desktop)]
    if let Some(update) = controls::desktop_release(s, p, "desktop-download") {
        list = list.child(update);
    }
    let (list, busy) = connections(s, p, list, false);
    if busy {
        list.child(setup_actions(p))
    } else {
        list.child(welcome(
            p,
            crate::ui::room() - 2. * controls::GUTTER,
            height,
        ))
    }
}

fn connections(s: &State, p: &Palette, mut list: El, menu: bool) -> (El, bool) {
    if let Link::Failed(why) = &s.link
        && (s.device.is_none() || cfg!(target_os = "android"))
    {
        let error = s
            .device
            .as_ref()
            .map_or_else(|| why.clone(), |d| format!("{}\n{why}", d.name));
        list = list.child(surface::note(p, error).color(p.bad));
    }
    let mut extra = false;
    for session in s.manager.others.iter().filter(|other| other.is_reading()) {
        extra = true;
        list = list.child(surface::reading(p, session));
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
        if menu {
            if matches!(session.map(|other| &other.link), Some(Link::Failed(_))) {
                list = list.child(surface::note(p, hint.clone()).color(p.bad));
            }
            list = list.child(
                controls::outline(
                    p,
                    format!("connect-found/{i}"),
                    &format!("{} {title}", tr!("devices.connect")),
                    true,
                    move |s| s.open_found(&found, true),
                )
                .help(hint),
            );
            continue;
        }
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
    (list, extra)
}

#[cfg(not(desktop))]
fn appearance(s: &State, p: &Palette) -> El {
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

pub(crate) fn project_links(p: &Palette) -> El {
    let link = |key: &'static str, label: &'static str, url: &str, icon: El| {
        controls::project_link(p, key, label, url)
            .help(label)
            .w(36.)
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
            "https://github.com/wildingstudios/KeyHoarder",
            logo(
                include_str!("../../../assets/icons/github.path"),
                496.,
                20.,
                p.text,
            ),
        ))
}

fn setup_actions(p: &Palette) -> El {
    let install = controls::primary(
        p,
        "nav/Firmware",
        tr!("devices.install_firmware"),
        true,
        State::show_installer,
    );
    let add = controls::outline(
        p,
        "add-virtual",
        tr!("devices.add_virtual"),
        true,
        State::choose_virtual,
    );
    let actions = if crate::ui::room() < 410. {
        col().w_full()
    } else {
        row().flex_wrap()
    };
    col()
        .gap(8.)
        .child(
            actions
                .gap(8.)
                .children((!cfg!(target_os = "android")).then_some(install))
                .child(add),
        )
        .children(crate::ui::linux::setup(p, "linux-setup"))
        .children(cfg!(target_os = "android").then(|| {
            text(tr!("devices.privacy_policy"))
                .font(theme::STRONG)
                .color(if p.dark { p.accent_soft } else { p.accent })
                .self_start()
                .focusable(true)
                .wrap()
                .href("https://keyhoarder.com/android-privacy.html")
        }))
}

fn welcome(p: &Palette, width: f32, height: f32) -> El {
    let hint = if !device::supported() {
        tr!("devices.to_connect_a_real_keyboard_open_this")
    } else if !device::usb_supported() {
        tr!("devices.bluetooth_firmware")
    } else if cfg!(target_os = "android") {
        tr!("devices.android")
    } else if cfg!(target_arch = "wasm32") {
        tr!("devices.choose_install_firmware_for_a_first_install")
    } else {
        tr!("devices.connect_automatically")
    };
    let stacked = width < 680.;
    let w = if stacked {
        (width - 52.).clamp(90., 300.)
    } else {
        (width * 0.41).min(height.max(400.))
    };
    let board = keyboards::demo();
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
        .child(setup_actions(p));
    let preview = col().items_center().gap(12.).child(preview).child(
        controls::outline(
            p,
            "try-demo",
            &tr!("manager.name_virtual", name = board.display_name),
            true,
            |s| s.add_virtual(keyboards::demo()),
        )
        .px(10.),
    );
    let card = if stacked {
        col().child(message).child(preview)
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

pub fn details(editor: &State, p: &Palette, height: f32) -> Option<El> {
    let id = editor.ui.details?;
    let s = std::iter::once(editor)
        .chain(&editor.manager.others)
        .find(|s| s.id == id)?;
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
        .child(fact(p, tr!("devices.firmware"), d.version.clone()))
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
        facts = facts.child(surface::note(p, tr!("devices.missing_manifest")));
    }
    if let Some(sides) = kb.battery_sides() {
        facts = facts.child(battery::cards(p, s, sides));
    }
    let actions = row()
        .gap(8.)
        .flex_wrap()
        .justify_end()
        .child(controls::danger(
            p,
            format!("disconnect/{id}"),
            if s.simulated() {
                tr!("devices.remove")
            } else {
                tr!("devices.disconnect")
            },
            !s.saving && !s.discarding,
            move |s| s.remove_session(id),
        ))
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
        .key("keyboard-setup")
        .w_full()
        .pt(crate::ui::header_padding())
        .pb(SPACING)
        .child(choices(s, p, height));
    body(p, col().w_full().pl(controls::GUTTER).child(page))
}
