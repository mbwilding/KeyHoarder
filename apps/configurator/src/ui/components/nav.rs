//! Keyboard selection and editor commands.

use super::Icon;
use crate::app::{AppPanel, Link, Page, State};
use crate::ui::pages::devices;
use crate::ui::theme::{self, Palette};
use rune::{Color, El, Shape, col, el, row, text};

pub fn page_icon(page: Page) -> Icon {
    match page {
        Page::Layout => Icon::Keyboard,
        Page::Firmware => Icon::Firmware,
        Page::Screens => Icon::Screen,
        Page::Preferences => Icon::Settings,
    }
}

const TOUCH_ICON: f32 = 40.;
pub(crate) const LOGO: f32 = 36.;

fn command(
    p: &Palette,
    key: String,
    title: &str,
    image: El,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let size = if crate::ui::room() < crate::ui::COMPACT_HEADER {
        TOUCH_ICON
    } else {
        36.
    };
    el().size(size, size)
        .hover_fill(p.tool_hover)
        .hover_brightness(if p.dark { 1.2 } else { 0.9 })
        .press_brightness(0.8)
        .press_scale(0.90)
        .key(key)
        .role("button")
        .label(title)
        .help(title)
        .focusable(true)
        .center()
        .radius(theme::RADIUS)
        .child(image)
        .on_press(action)
}

fn item(p: &Palette, page: Page) -> El {
    command(
        p,
        format!("nav/{page:?}"),
        if page == Page::Preferences {
            tr!("preferences.keyboard_settings")
        } else if page == Page::Firmware {
            tr!("devices.firmware")
        } else {
            page.title()
        },
        page_icon(page).badge(p, 32.),
        move |s| s.go(page),
    )
}

fn selector(s: &State, p: &Palette, height: f32, width: f32, compact: bool) -> El {
    use super::select;
    let room = crate::ui::room();
    let touch = room < crate::ui::COMPACT_HEADER;
    let tight = touch && width < 124.;
    let font = if !touch {
        theme::STRONG
    } else if width < 90. {
        theme::SMALL
    } else {
        theme::TOOL
    };
    let arrow = || {
        el().size(14., 14.).shape(
            Shape::new()
                .stroke_svg("M2 4l5 5 5-5", 1.5, rune::LineCap::Round, p.soft)
                .view_box(14., 14.),
        )
    };
    let experimental = s
        .ready()
        .and_then(|kb| kb.layout)
        .is_some_and(|b| b.experimental);
    let mut label = col().grow(1.).shrink();
    let name = if touch || s.simulated() {
        if !experimental && (tight || s.simulated()) {
            label = label.child(
                row()
                    .items_center()
                    .justify_between()
                    .child(text(s.connection_label()).font(theme::TINY).color(p.muted))
                    .children(tight.then(arrow)),
            );
        }
        let limit = width - if tight { 6. } else { 42. };
        let fits = |label: &str| rune::text::measure(label, &[], font, None).0 <= limit;
        let board = s.ready().and_then(|kb| kb.layout);
        board
            .map_or(tr!("manager.keyboard"), |board| {
                if fits(board.display_name) {
                    return board.display_name;
                }
                let mut model = board
                    .display_name
                    .strip_prefix(board.brand)
                    .unwrap_or(board.display_name)
                    .trim();
                while !fits(model) {
                    let Some((shorter, _)) = model.rsplit_once(' ') else {
                        break;
                    };
                    model = shorter;
                }
                model
            })
            .to_owned()
    } else {
        let mut name = s.session_name();
        let limit = width - 42.;
        while rune::text::measure(&name, &[], font, None).0 > limit {
            let Some((shorter, _)) = name.rsplit_once(' ') else {
                break;
            };
            name = shorter.to_owned();
        }
        name
    };
    if experimental {
        label = label.child(
            row()
                .items_center()
                .gap(6.)
                .child(super::controls::experimental(p).key("editor-experimental"))
                .children(
                    (!touch && s.simulated())
                        .then(|| text(s.connection_label()).font(theme::TINY).color(p.muted)),
                ),
        );
    }
    let label = label.child(text(name).font(font).color(p.text).truncate());
    let trigger = p
        .frame(row(), p.line)
        .key("keyboard-select")
        .role("button")
        .focusable(true)
        .label(tr!("nav.choose_keyboard"))
        .help(s.session_name())
        .w_full()
        .h(40.)
        .px(if tight { 3. } else { 10. })
        .items_center()
        .gap(if tight { 3. } else { 8. })
        .radius(theme::RADIUS)
        .fill(if p.dark {
            p.sidebar.alpha(0.25)
        } else {
            p.well
        })
        .hover_fill(if p.dark { p.raised } else { p.tool_hover })
        .hover_border(p.accent)
        .press_brightness(0.88)
        .press_scale(0.97)
        .child(label)
        .children((!tight || experimental).then(arrow))
        .expanded(s.manager.menu)
        .on_press(State::toggle_keyboards);
    let menu = s.manager.menu.then(|| devices::menu(s, p, height, compact));
    let dropdown = select::dropdown(trigger, menu, |s| s.manager.menu = false);
    if touch {
        dropdown.flex_basis(0.).grow(1.).min_w(0.)
    } else {
        dropdown.w(198.)
    }
}

/// Whether a keyboard is connected, or its battery levels once they are known.
pub fn status(s: &State, p: &Palette) -> El {
    let (dot, line) = match &s.link {
        Link::Idle => (p.faint, tr!("nav.no_keyboard")),
        Link::Connecting => (p.warn, tr!("nav.connecting")),
        Link::Connected(_) => (p.good, tr!("battery.connected")),
        Link::Failed(_) => (p.bad, tr!("nav.failed")),
    };
    let compact = crate::ui::room() < crate::ui::SMALL_HEADER;
    let group = p
        .frame(row(), p.line)
        .h(p.button_height())
        .items_center()
        .radius(theme::RADIUS)
        .fill(p.sidebar.alpha(0.18));
    let marker = |colour| el().size(7., 7.).radius(4.).fill(colour);
    let Some(sides) = s.ready().and_then(|kb| kb.battery_sides()) else {
        return group
            .key("link-status")
            .gap(7.)
            .px(10.)
            .child(marker(dot))
            .child(text(line).font(theme::SMALL).color(p.soft));
    };
    let mut group = group.key("battery-status");
    for (index, side) in sides.iter().enumerate() {
        let name = if sides.len() == 1 {
            tr!("manager.keyboard")
        } else {
            [tr!("nav.left"), tr!("nav.right")][index]
        };
        let status = super::battery::status(side, s.simulated());
        let gauge = super::battery::Gauge::new(p, s.ready().and_then(|kb| kb.layout), side);
        let hint = gauge.hint(s, index, format!("{name} · {status} · {}", gauge.label()));
        if index > 0 {
            group = group.child(el().size(1., 18.).fill(p.line));
        }
        group = group.child(
            row()
                .key(format!("battery/{index}"))
                .h(p.button_height() - 2.)
                .px(if compact { 5. } else { 10. })
                .gap(if compact { 3. } else { 5. })
                .center()
                .label(hint.clone())
                .help(hint)
                .children(
                    (sides.len() == 2)
                        .then(|| text(["L", "R"][index]).font(theme::SMALL).color(p.soft)),
                )
                .child(gauge.icon()),
        );
    }
    group
}

pub fn logo(p: &Palette, size: f32) -> El {
    let g = p.gradient;
    let u = size / 52.0;
    let stroke = size / LOGO;
    el().size(size, size)
        .radius(13.0 * u)
        .gradient(g.start, g.end)
        .child(
            el().pin(Some(6.0 * u), Some(3.0 * u), Some(6.0 * u), Some(9.0 * u))
                .radius(9.0 * u)
                .fill(Color::WHITE.alpha(0.18)),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).shape(
                rune::Shape::new()
                    .stroke_svg(
                        "M15 17h22M15 29h22",
                        3.5 * stroke,
                        rune::LineCap::Round,
                        p.on_dark.alpha(0.75),
                    )
                    .stroke_svg(
                        "M31 17h.01M21 29h.01",
                        10.5 * stroke,
                        rune::LineCap::Round,
                        p.on_dark,
                    )
                    .view_box(52.0, 52.0),
            ),
        )
}

pub fn bar(s: &State, p: &Palette, height: f32, width: f32, tools: Option<El>) -> El {
    let mut firmware = item(p, Page::Firmware);
    if let Some((title, badge)) = super::controls::firmware_badge(s, p, 18.) {
        firmware = firmware
            .label(title.clone())
            .help(title)
            .child(badge.key("firmware-badge").absolute(21., -2.).inert());
    }
    let gap = if width < 244. {
        0.
    } else if width < 260. {
        2.
    } else if crate::ui::room() < crate::ui::COMPACT_HEADER {
        4.
    } else {
        6.
    };
    let screens = s.ready().is_some_and(|kb| kb.screens.is_some());
    let compact = width < if screens { 390. } else { 340. };
    let show_logo = (!cfg!(target_arch = "wasm32") || !compact) && (!screens || width >= 290.);
    let logo_space = if show_logo { LOGO + gap } else { 0. };
    let download_space = if cfg!(target_arch = "wasm32") {
        36. + gap
    } else {
        0.
    };
    let extra = if !compact {
        AppPanel::ALL.len() as f32 * (TOUCH_ICON + gap)
    } else {
        0.
    };
    let selector_width = width
        + if cfg!(target_os = "android") {
            TOUCH_ICON + gap
        } else {
            0.
        }
        - logo_space
        - download_space
        - (if screens { 4. } else { 3. }) * (TOUCH_ICON + gap)
        - extra;
    let mut bar = row()
        .items_center()
        .gap(gap)
        .children(show_logo.then(|| logo(p, LOGO).key("app-logo").inert()))
        .child(selector(s, p, height, selector_width, compact))
        .children(tools)
        .children(screens.then(|| item(p, Page::Screens)))
        .children((!cfg!(target_os = "android")).then_some(firmware))
        .child(item(p, Page::Preferences));
    if !compact {
        bar = bar.children(AppPanel::ALL.map(|panel| {
            let button = command(
                p,
                panel.key().into(),
                panel.title(),
                panel.icon().badge(p, 32.),
                move |s| s.open_panel(panel),
            );
            panel.update_badge(s, p, button)
        }));
    }
    bar = bar.child(command(
        p,
        "expand".into(),
        tr!("nav.expand_keyboard"),
        Icon::Expand.badge(p, 32.),
        State::toggle_expanded,
    ));
    #[cfg(target_arch = "wasm32")]
    let bar = bar.child(super::controls::desktop_download(
        s,
        p,
        crate::ui::room() < crate::ui::COMPACT_HEADER,
    ));
    bar
}
