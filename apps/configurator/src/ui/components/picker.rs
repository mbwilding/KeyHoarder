//! The key picker: tabs of everything a key can do. It calls [`State::pick`] with a key code,
//! and the page decides what that code is assigned to.

use super::controls::{check, chip, field, tool};
use super::surface::heading;
use crate::app::{Keyboard, State};
use crate::model::keycode::{self as kc, Action, Special};
use crate::ui::theme::{self, Palette};
use rune::{El, ScrollSpec, col, el, row, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerTab {
    #[default]
    Keys,
    Layers,
    Macros,
    Superkeys,
    Media,
    Mouse,
    Wireless,
}

impl PickerTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Keys => "Keys & Shortcuts",
            Self::Layers => "Layers & Modifiers",
            Self::Macros => "Macros",
            Self::Superkeys => "Superkeys",
            Self::Media => "Media & LED",
            Self::Mouse => "Mouse",
            Self::Wireless => "Wireless",
        }
    }
}

pub const HEIGHT: f32 = 372.0;
const KEY_W: f32 = 36.0;
const KEY_H: f32 = 28.0;
const KEY_GAP: f32 = 4.0;

/// Rows of the main block as HID usages with widths in key units.
const MAIN: [&[(u8, f32)]; 6] = [
    &[
        (41, 1.0),
        (0, 1.0),
        (58, 1.0),
        (59, 1.0),
        (60, 1.0),
        (61, 1.0),
        (0, 0.5),
        (62, 1.0),
        (63, 1.0),
        (64, 1.0),
        (65, 1.0),
        (0, 0.5),
        (66, 1.0),
        (67, 1.0),
        (68, 1.0),
        (69, 1.0),
    ],
    &[
        (53, 1.0),
        (30, 1.0),
        (31, 1.0),
        (32, 1.0),
        (33, 1.0),
        (34, 1.0),
        (35, 1.0),
        (36, 1.0),
        (37, 1.0),
        (38, 1.0),
        (39, 1.0),
        (45, 1.0),
        (46, 1.0),
        (42, 2.0),
    ],
    &[
        (43, 1.5),
        (20, 1.0),
        (26, 1.0),
        (8, 1.0),
        (21, 1.0),
        (23, 1.0),
        (28, 1.0),
        (24, 1.0),
        (12, 1.0),
        (18, 1.0),
        (19, 1.0),
        (47, 1.0),
        (48, 1.0),
        (49, 1.5),
    ],
    &[
        (57, 1.75),
        (4, 1.0),
        (22, 1.0),
        (7, 1.0),
        (9, 1.0),
        (10, 1.0),
        (11, 1.0),
        (13, 1.0),
        (14, 1.0),
        (15, 1.0),
        (51, 1.0),
        (52, 1.0),
        (40, 2.25),
    ],
    &[
        (225, 2.25),
        (29, 1.0),
        (27, 1.0),
        (6, 1.0),
        (25, 1.0),
        (5, 1.0),
        (17, 1.0),
        (16, 1.0),
        (54, 1.0),
        (55, 1.0),
        (56, 1.0),
        (229, 2.75),
    ],
    &[
        (224, 1.25),
        (227, 1.25),
        (226, 1.25),
        (44, 6.25),
        (230, 1.25),
        (231, 1.25),
        (101, 1.25),
        (228, 1.25),
    ],
];

const NAVIGATION: [&[(u8, f32)]; 6] = [
    &[(70, 1.0), (71, 1.0), (72, 1.0)],
    &[(73, 1.0), (74, 1.0), (75, 1.0)],
    &[(76, 1.0), (77, 1.0), (78, 1.0)],
    &[(0, 1.0)],
    &[(0, 1.0), (82, 1.0)],
    &[(80, 1.0), (81, 1.0), (79, 1.0)],
];

const NUMPAD: [&[(u8, f32)]; 6] = [
    &[(0, 1.0)],
    &[(83, 1.0), (84, 1.0), (85, 1.0), (86, 1.0)],
    &[(95, 1.0), (96, 1.0), (97, 1.0), (87, 1.0)],
    &[(92, 1.0), (93, 1.0), (94, 1.0)],
    &[(89, 1.0), (90, 1.0), (91, 1.0), (88, 1.0)],
    &[(98, 2.0), (99, 1.0)],
];

/// Keys without a place on the drawn blocks.
const EXTRA: [u8; 15] = [
    104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 50, 100, 102,
];

fn short(usage: u8) -> String {
    let label = kc::usage_label(usage).unwrap_or_default();
    label
        .strip_prefix("KP ")
        .map(str::to_owned)
        .unwrap_or(label)
}

/// Labels too long for one line of a picker key, split in two.
const STACKED: [(&str, [&str; 2]); 8] = [
    ("PRINT", ["Print", "Scr"]),
    ("SCROLL", ["Scroll", "Lock"]),
    ("PAUSE", ["Pause", "Break"]),
    ("HOME", ["Home", ""]),
    ("PGUP", ["Page", "Up"]),
    ("PGDN", ["Page", "Down"]),
    ("POWER", ["Power", ""]),
    ("ALTGR", ["Alt", "Gr"]),
];

/// A picker key's label, sized to stay inside a key `width` wide.
fn legend(label: &str, width: f32, color: rune::Color) -> El {
    // Semi bold capitals of this typeface run about two thirds of the size wide.
    let fit = |text: &str, largest: f32| {
        let count = text.chars().count().max(1) as f32;
        ((width - 6.0) / (0.68 * count)).clamp(7.0, largest)
    };
    let style = |size: f32| rune::TextStyle::new(size, 600.0);
    match STACKED.iter().find(|(name, _)| *name == label) {
        Some((_, [upper, lower])) if width <= KEY_W => {
            let size = fit(upper, 9.0).min(fit(lower, 9.0));
            let mut lines = col()
                .items_center()
                .child(text(*upper).font(style(size)).color(color));
            if !lower.is_empty() {
                lines = lines.child(text(*lower).font(style(size)).color(color));
            }
            lines
        }
        _ => super::key_label(label, style(fit(label, 12.0)), color),
    }
}

fn key(p: &Palette, usage: u8, width: f32, current: Option<u8>, enabled: bool) -> El {
    let w = width * KEY_W + (width - 1.0) * KEY_GAP;
    if usage == 0 {
        return el().size(w, KEY_H);
    }
    let selected = current == Some(usage);
    let b = el()
        .key(format!("pick/{usage}"))
        .role("button")
        .label(kc::usage_name(usage))
        .help(kc::usage_name(usage))
        .focusable(enabled)
        .disabled(!enabled)
        .size(w, KEY_H)
        .center()
        .radius(5.0)
        .fill(if selected { p.accent } else { p.chip })
        .child(legend(
            &short(usage),
            w,
            if enabled { p.text } else { p.faint },
        ));
    if enabled {
        b.hover_fill(if selected { p.accent } else { p.chip_hover })
            .on_press(move |s: &mut State| s.pick(u16::from(usage)))
    } else {
        b
    }
}

fn block(p: &Palette, rows: &[&[(u8, f32)]], current: Option<u8>, enabled: bool) -> El {
    let mut block = col().gap(KEY_GAP);
    for keys in rows {
        let mut line = row().gap(KEY_GAP);
        for &(usage, width) in *keys {
            line = line.child(key(p, usage, width, current, enabled));
        }
        block = block.child(line);
    }
    block
}

fn keys_tab(s: &State, p: &Palette, code: Option<u16>) -> El {
    let enabled = code.is_some();
    let (current, mods) = match code.map(kc::decode) {
        Some(Action::Key { usage, mods }) => (Some(usage), mods),
        _ => (None, 0),
    };
    let mut extra = row().gap(KEY_GAP).flex_wrap();
    for usage in EXTRA {
        extra = extra.child(key(p, usage, 1.0, current, enabled));
    }
    let mut shortcut = row()
        .gap(6.0)
        .items_center()
        .child(
            text("Create a shortcut")
                .font(theme::STRONG)
                .color(if current.is_some() { p.text } else { p.faint }),
        )
        .child(el().w(2.0));
    for (flag, name, label) in [
        (kc::SHIFT, "Shift", "Shift"),
        (kc::CTRL, "Control", "CTRL"),
        (kc::GUI, "OS", "OS"),
        (kc::ALT, "Alt", "Alt"),
        (kc::ALTGR, "AltGr", "Alt Gr."),
    ] {
        let can = current.is_some();
        let next = code.unwrap_or(0) ^ flag;
        shortcut = shortcut.child(check(
            p,
            format!("mod/{name}"),
            label,
            mods & flag != 0,
            can,
            move |s: &mut State| s.pick(next),
        ));
    }
    let basics = row()
        .gap(6.0)
        .items_center()
        .child(solid(
            p,
            "pick/none",
            "No Key",
            p.accent,
            enabled,
            |s: &mut State| s.pick(kc::NO_KEY),
        ))
        .child(solid(
            p,
            "pick/transparent",
            "Transparent",
            p.chip,
            enabled,
            |s: &mut State| s.pick(kc::TRANSPARENT),
        ))
        .child(el().w(1.0).h(28.0).mx(6.0).fill(p.line));
    let open = s.ui.custom_open;
    let basics = if open {
        basics
            .child(field(
                p,
                "custom-code",
                "Key code",
                &s.ui.custom_code,
                78.0,
                |s: &mut State| &mut s.ui.custom_code,
                State::apply_custom_code,
            ))
            .child(tool(
                p,
                "custom-code-set",
                "Set code",
                enabled,
                State::apply_custom_code,
            ))
    } else {
        basics
    };
    let basics = basics.child(
        el().key("custom-toggle")
            .role("button")
            .label("Key code")
            .help("Set a raw key code")
            .focusable(true)
            .size(36.0, 36.0)
            .center()
            .radius(theme::RADIUS)
            .fill(if open { p.accent } else { p.chip })
            .hover_brightness(1.15)
            .on_press(|s: &mut State| s.ui.custom_open = !s.ui.custom_open)
            .child(
                el().size(20.0, 20.0).shape(
                    rune::Shape::new()
                        .stroke_svg(
                            "M14.5 6a4 4 0 0 0-5 5L4 16.5 7.5 20 13 14.5a4 4 0 0 0 5-5l-2.5 2.5-2-2z",
                            1.5,
                            rune::LineCap::Round,
                            p.text,
                        )
                        .view_box(24.0, 24.0),
                ),
            ),
    );
    let mut well = col()
        .gap(10.0)
        .padding(10.0)
        .radius(theme::RADIUS)
        .fill(p.raised.alpha(0.6))
        .child(
            row()
                .gap(12.0)
                .flex_wrap()
                .child(block(p, &MAIN, current, enabled))
                .child(block(p, &NAVIGATION, current, enabled))
                .child(block(p, &NUMPAD, current, enabled)),
        )
        .child(extra);
    if !enabled {
        well = well.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(
                    text("Select a key in the keyboard above to start")
                        .font(theme::TITLE)
                        .color(p.text),
                ),
        );
    }
    col().gap(14.0).child(well).child(
        row()
            .gap(8.0)
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(shortcut)
            .child(basics),
    )
}

/// A filled button of the picker's bottom row.
fn solid(
    p: &Palette,
    key: &str,
    label: &str,
    fill: rune::Color,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let b = el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(enabled)
        .disabled(!enabled)
        .h(36.0)
        .px(28.0)
        .center()
        .radius(theme::RADIUS)
        .fill(if enabled { fill } else { fill.alpha(0.45) })
        .child(
            text(label)
                .font(theme::STRONG)
                .color(if enabled { p.text } else { p.soft }),
        );
    if enabled {
        b.hover_brightness(1.15).on_press(action)
    } else {
        b
    }
}

fn group(p: &Palette, title: &str, chips: El) -> El {
    col().gap(8.0).child(heading(p, title)).child(chips)
}

fn code_chip(p: &Palette, label: &str, tip: String, target: u16, code: Option<u16>) -> El {
    chip(
        p,
        format!("pick/code/{target}"),
        label,
        code == Some(target),
        code.is_some(),
        move |s: &mut State| s.pick(target),
    )
    .help(tip)
}

fn layers_tab(kb: &Keyboard, p: &Palette, code: Option<u16>) -> El {
    let numbered = |base: u16, count: u8| {
        let mut line = row().gap(6.0).flex_wrap();
        for n in 0..count {
            let target = base + u16::from(n);
            line = line.child(
                code_chip(
                    p,
                    &(u16::from(n) + 1).to_string(),
                    format!("{}: {}", kc::name(target), kb.layer_title(n)),
                    target,
                    code,
                )
                .size(34.0, 34.0)
                .px(0.0)
                .py(0.0)
                .center(),
            );
        }
        line
    };
    let layers = kb.layers();
    let mut oneshot = row().gap(6.0).flex_wrap();
    for n in 0..8u8 {
        let target = kc::ONESHOT_MODIFIER + u16::from(n);
        oneshot = oneshot.child(code_chip(
            p,
            &kc::usage_name(kc::FIRST_MODIFIER + n),
            kc::name(target),
            target,
            code,
        ));
    }
    let tap = code.and_then(kc::tap_usage);
    let plain = tap.map(u16::from);
    let mut dual = row().gap(6.0).flex_wrap();
    for (index, name) in kc::DUAL_MODIFIERS {
        let target = tap.map(|t| kc::dual_modifier(index, t));
        let on = target.is_some() && target == code;
        let next = if on { plain } else { target };
        dual = dual.child(chip(
            p,
            format!("dual/mod/{index}"),
            name,
            on,
            tap.is_some(),
            move |s: &mut State| {
                if let Some(code) = next {
                    s.pick(code);
                }
            },
        ));
    }
    for n in 0..layers.min(kc::DUAL_LAYERS) {
        let target = tap.map(|t| kc::dual_layer(n, t));
        let on = target.is_some() && target == code;
        let next = if on { plain } else { target };
        dual = dual.child(chip(
            p,
            format!("dual/layer/{n}"),
            &format!("Layer {}", n + 1),
            on,
            tap.is_some(),
            move |s: &mut State| {
                if let Some(code) = next {
                    s.pick(code);
                }
            },
        ));
    }
    let hint = match tap {
        Some(usage) => format!("{} on tap, and when held:", kc::usage_name(usage)),
        None => "Assign an ordinary key first, then choose what it does when held.".into(),
    };
    col()
        .gap(16.0)
        .child(
            row()
                .gap(32.0)
                .child(group(
                    p,
                    "Layer shift while held",
                    numbered(kc::LAYER_SHIFT, layers),
                ))
                .child(group(p, "Move to layer", numbered(kc::LAYER_LOCK, layers))),
        )
        .child(
            row()
                .gap(32.0)
                .child(group(
                    p,
                    "One shot layer",
                    numbered(kc::ONESHOT_LAYER, layers.min(kc::ONESHOT_LAYERS)),
                ))
                .child(group(
                    p,
                    "Other",
                    row().child(code_chip(
                        p,
                        "Caps Word",
                        kc::name(kc::CAPS_WORD),
                        kc::CAPS_WORD,
                        code,
                    )),
                )),
        )
        .child(group(p, "One shot modifier", oneshot))
        .child(group(
            p,
            "Dual function",
            col()
                .gap(8.0)
                .child(text(hint).font(theme::BODY).color(p.soft))
                .child(dual),
        ))
}

fn numbered_tab(
    p: &Palette,
    title: &str,
    empty: &str,
    base: u16,
    summaries: Vec<String>,
    code: Option<u16>,
) -> El {
    if summaries.is_empty() {
        return group(p, title, text(empty).font(theme::BODY).color(p.muted));
    }
    let mut list = row().gap(6.0).flex_wrap();
    for (n, summary) in summaries.into_iter().enumerate() {
        let target = base + n as u16;
        list = list.child(code_chip(
            p,
            &format!("#{}  {summary}", n + 1),
            kc::name(target),
            target,
            code,
        ));
    }
    group(p, title, list)
}

fn specials(p: &Palette, title: &str, list: &'static [Special], code: Option<u16>) -> El {
    let mut line = row().gap(6.0).flex_wrap();
    for s in list {
        line = line.child(code_chip(
            p,
            s.name,
            format!("{} {}", s.top, s.label),
            s.code,
            code,
        ));
    }
    group(p, title, line)
}

/// A short description of what a list of key codes does, for chips and previews.
pub fn summary(codes: impl Iterator<Item = u16>) -> String {
    let parts: Vec<String> = codes
        .filter(|&c| c > 1)
        .take(4)
        .map(|c| {
            let legend = kc::describe(c);
            format!("{}{}", legend.top.replace(" /", "/"), legend.label)
        })
        .collect();
    if parts.is_empty() {
        "Empty".into()
    } else {
        parts.join(" ")
    }
}

/// Which tabs a picker offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Keys,
    Special,
}

/// The picker. `code` is what is being edited; `None` disables the choices.
pub fn picker(s: &State, p: &Palette, code: Option<u16>, nested: bool) -> El {
    scoped(s, p, code, nested, Scope::All)
}

pub fn scoped(s: &State, p: &Palette, code: Option<u16>, nested: bool, scope: Scope) -> El {
    let Some(kb) = s.ready() else { return el() };
    let shown = match scope {
        Scope::Keys => PickerTab::Keys,
        Scope::Special if s.ui.picker == PickerTab::Keys => PickerTab::Layers,
        _ => s.ui.picker,
    };
    let features = kb.layout.map(|l| l.features);
    let mut tabs = col().w(192.0).gap(2.0);
    for tab in [
        PickerTab::Keys,
        PickerTab::Layers,
        PickerTab::Macros,
        PickerTab::Superkeys,
        PickerTab::Media,
        PickerTab::Mouse,
        PickerTab::Wireless,
    ] {
        let offered = match tab {
            PickerTab::Keys => scope != Scope::Special,
            PickerTab::Macros => features.is_none_or(|f| f.macros),
            // A Superkey cannot run another Superkey.
            PickerTab::Superkeys => !nested && features.is_none_or(|f| f.superkeys),
            PickerTab::Mouse => features.is_none_or(|f| f.mouse_keys),
            PickerTab::Wireless => features.is_none_or(|f| f.wireless),
            _ => true,
        };
        if !offered {
            continue;
        }
        let active = shown == tab;
        tabs = tabs.child(
            row()
                .key(format!("picker-tab/{tab:?}"))
                .role("tab")
                .label(tab.title())
                .focusable(true)
                .w_full()
                .gap(8.0)
                .items_center()
                .pl(10.0)
                .h(if active { 40.0 } else { 36.0 })
                .radius(4.0)
                .fill(if active { p.well } else { p.well.alpha(0.0) })
                .hover_fill(p.well)
                .on_press(move |s: &mut State| s.ui.picker = tab)
                .child(el().size(20.0, 20.0).shape(
                    rune::Shape::new()
                        .stroke_svg(
                            match tab {
                                PickerTab::Keys => {
                                    "M3 6h18v12H3zM6.5 10h1M10 10h1M13.5 10h1M17 10h.5M7 14h10"
                                }
                                PickerTab::Layers => "M12 4 3 9l9 5 9-5zM3 14l9 5 9-5",
                                PickerTab::Macros => {
                                    "M5 6h14v12H5zM2 9v6M22 9v6M9 10h.01M15 10h.01M9 14h6"
                                }
                                PickerTab::Superkeys => "M13 2 5 13h6l-1 9 8-11h-6z",
                                PickerTab::Media => {
                                    "M9 18V6l9-2v3M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0"
                                }
                                PickerTab::Mouse => "M7 9a5 5 0 0 1 10 0v6a5 5 0 0 1-10 0zM12 4v5",
                                PickerTab::Wireless => {
                                    "M4 10a12 12 0 0 1 16 0M7 13.5a7.5 7.5 0 0 1 10 0M10 17a3 3 0 0 1 4 0"
                                }
                            },
                            1.5,
                            rune::LineCap::Round,
                            if active { p.text } else { p.soft },
                        )
                        .view_box(24.0, 24.0),
                ))
                .child(text(tab.title()).font(theme::STRONG).color(if active {
                    p.text
                } else {
                    p.soft
                }))
                .child(el().grow(1.0))
                .child(el().w(3.0).h(20.0).radius(2.0).gradient(
                    if active { p.pink } else { p.pink.alpha(0.0) },
                    if active {
                        p.violet
                    } else {
                        p.violet.alpha(0.0)
                    },
                )),
        );
    }
    let content = match shown {
        PickerTab::Keys => keys_tab(s, p, code),
        PickerTab::Layers => layers_tab(kb, p, code),
        PickerTab::Macros => numbered_tab(
            p,
            "Run a macro",
            "No macros yet. Create one in the Macro Editor.",
            kc::MACRO,
            kb.macros
                .iter()
                .map(crate::ui::pages::macros::summary)
                .collect(),
            code,
        ),
        PickerTab::Superkeys => numbered_tab(
            p,
            "Use a Superkey",
            "No Superkeys yet. Create one in the Superkeys Editor.",
            kc::SUPERKEY,
            kb.superkeys
                .iter()
                .map(|k| summary(k.iter().copied()))
                .collect(),
            code,
        ),
        PickerTab::Media => col()
            .gap(16.0)
            .child(specials(p, "Media", &kc::MEDIA[..8], code))
            .child(specials(p, "Lighting", kc::LED, code))
            .child(specials(p, "System", kc::SYSTEM, code)),
        PickerTab::Mouse => col()
            .gap(16.0)
            .child(specials(p, "Buttons", kc::MOUSE_BUTTONS, code))
            .child(specials(p, "Movement", kc::MOUSE_MOVE, code))
            .child(specials(p, "Wheel", kc::MOUSE_WHEEL, code)),
        PickerTab::Wireless => col()
            .gap(16.0)
            .child(specials(p, "Wireless", kc::WIRELESS, code)),
    };
    let mut shell = row().key("picker").w_full().h(HEIGHT).gap(8.0);
    if scope != Scope::Keys {
        shell = shell.child(tabs);
    }
    shell.child(
        col()
            .grow(1.0)
            .shrink()
            .h_full()
            .radius(theme::RADIUS)
            .fill(p.card)
            .child(
                col()
                    .key("picker-content")
                    .grow(1.0)
                    .min_h(0.0)
                    .px(10.0)
                    .py(14.0)
                    .scroll(ScrollSpec::default())
                    .child(content.key(format!("picker-tab-content/{shown:?}"))),
            ),
    )
}
