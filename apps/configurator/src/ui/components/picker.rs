//! The key picker: tabs of everything a key can do. It calls [`State::pick`] with a key code,
//! and the page decides what that code is assigned to.

use super::controls::{chip, field, tool};
use super::surface::heading;
use crate::app::{Keyboard, State};
use crate::model::keycode::{self as kc, Action, Special};
use crate::platform::Modifier;
use crate::ui::theme::{self, Palette};
use rune::{El, ScrollSpec, col, el, row, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerTab {
    #[default]
    Keys,
    Layers,
    Macros,
    Media,
    Mouse,
    Wireless,
    Combos,
    Colors,
}

impl PickerTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Keys => "Keys & Shortcuts",
            Self::Layers => "Layers & Modifiers",
            Self::Macros => "Macros",
            Self::Media => "Media & LED",
            Self::Mouse => "Mouse",
            Self::Wireless => "Wireless",
            Self::Combos => "Combos",
            Self::Colors => "Colours",
        }
    }
}

pub const HEIGHT: f32 = 340.0;
/// The least width the drawn keyboard fits in without wrapping its number pad.
pub const WIDTH: f32 = 1190.0;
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

/// The cluster right of the main block. The F13 to F24 menu sits above it.
const NAVIGATION: [&[(u8, f32)]; 5] = [
    &[(70, 1.0), (71, 1.0), (72, 1.0)],
    &[(73, 1.0), (74, 1.0), (75, 1.0)],
    &[(76, 1.0), (77, 1.0), (78, 1.0)],
    &[(0, 1.0), (82, 1.0)],
    &[(80, 1.0), (81, 1.0), (79, 1.0)],
];

/// The number pad without its right column, which holds the two tall keys.
const NUMPAD: [&[(u8, f32)]; 5] = [
    &[(83, 1.0), (84, 1.0), (85, 1.0)],
    &[(95, 1.0), (96, 1.0), (97, 1.0)],
    &[(92, 1.0), (93, 1.0), (94, 1.0)],
    &[(89, 1.0), (90, 1.0), (91, 1.0)],
    &[(98, 2.0), (99, 1.0)],
];

/// What a picker key shows.
enum Legend {
    One(&'static str),
    /// Two lines of the same size.
    Two(&'static str, &'static str),
    /// A main legend with a fainter second one, such as a digit and its shifted symbol.
    Pair(&'static str, &'static str),
    Icon(&'static str),
    Glyph(crate::platform::Glyph),
    Name(String),
}

const UP: &str = "M12 19V5M6 11l6-6 6 6";
const DOWN: &str = "M12 5v14M6 13l6 6 6-6";
const LEFT: &str = "M19 12H5M11 6l-6 6 6 6";
const RIGHT: &str = "M5 12h14M13 6l6 6-6 6";

fn glyph(modifier: Modifier) -> Option<Legend> {
    crate::platform::current().icon(modifier).map(Legend::Glyph)
}

fn legend(usage: u8) -> Legend {
    use Legend::{Icon, Name, One, Pair, Two};
    match usage {
        30 => Pair("1", "!"),
        31 => Pair("2", "@"),
        32 => Pair("3", "#"),
        33 => Pair("4", "$"),
        34 => Pair("5", "%"),
        35 => Pair("6", "^"),
        36 => Pair("7", "&"),
        37 => Pair("8", "*"),
        38 => Pair("9", "("),
        39 => Pair("0", ")"),
        40 => Icon("M19 6v7H6M10 9l-4 4 4 4"),
        42 => Icon("M9 6h11v12H9l-5-6zM12.5 10l4 4M16.5 10l-4 4"),
        43 => Icon("M4 9h13M13 5l4 4-4 4M20 5v8M20 16H7M11 12l-4 4 4 4M4 12v8"),
        44 => Icon("M5 10v4h14v-4"),
        45 => Pair("-", "_"),
        46 => Pair("=", "+"),
        47 => Pair("[", "{"),
        48 => Pair("]", "}"),
        49 => Pair("\\", "|"),
        51 => Pair(";", ":"),
        52 => Pair("'", "\""),
        53 => Pair("`", "~"),
        54 => Pair(",", "<"),
        55 => Pair(".", ">"),
        56 => Pair("/", "?"),
        57 => Icon("M12 4l8 9h-4.5v3h-7v-3H4zM8.5 20h7"),
        70 => Two("Print", "Scr"),
        71 => Two("Scroll", "Lock"),
        72 => Two("Pause", "Break"),
        73 => One("Ins"),
        74 => One("Home"),
        75 => Two("Page", "Up"),
        76 => One("Del"),
        77 => One("End"),
        78 => Two("Page", "Dwn"),
        79 => Icon(RIGHT),
        80 => Icon(LEFT),
        81 => Icon(DOWN),
        82 => Icon(UP),
        83 => Two("Num", "Lock"),
        84 => One("/"),
        85 => One("*"),
        86 => One("-"),
        87 => One("+"),
        88 => One("Enter"),
        89 => Pair("1", "End"),
        90 => Pair("2", "\u{2193}"),
        91 => Pair("3", "PgDw"),
        92 => Pair("4", "\u{2190}"),
        93 => One("5"),
        94 => Pair("6", "\u{2192}"),
        95 => Pair("7", "Home"),
        96 => Pair("8", "\u{2191}"),
        97 => Pair("9", "PgUp"),
        98 => Pair("0", "Ins"),
        99 => Pair(".", "Del"),
        101 => Icon("M5 7h14M5 12h14M5 17h14"),
        224 | 228 => One("Ctrl"),
        225 | 229 => Icon("M12 4l8 9h-4.5v6h-7v-6H4z"),
        226 | 230 => glyph(Modifier::Alt).unwrap_or(One("Alt")),
        227 | 231 => glyph(Modifier::Os).unwrap_or(One("OS")),
        _ => Name(kc::usage_label(usage).unwrap_or_default()),
    }
}

fn face(p: &Palette, usage: u8, width: f32, stacked: bool, color: rune::Color) -> El {
    // Semi bold letters of this typeface run about two thirds of the size wide.
    let fit = |text: &str, largest: f32| {
        let count = text.chars().count().max(1) as f32;
        ((width - 6.0) / (0.66 * count)).clamp(6.5, largest)
    };
    let style = |size: f32| rune::TextStyle::new(size, 600.0);
    let line = |label: &str, size: f32, color| super::key_label(label, style(size), color);
    match legend(usage) {
        Legend::One(label) => line(label, fit(label, 12.0), color),
        Legend::Name(label) => line(&label, fit(&label, 12.0), color),
        Legend::Two(upper, lower) => col()
            .items_center()
            .child(line(upper, 8.5, color))
            .child(line(lower, 8.5, color)),
        Legend::Pair(main, second) if stacked => col()
            .items_center()
            .child(line(main, 11.0, color))
            .child(line(second, fit(second, 8.0), p.faint)),
        Legend::Pair(main, second) => row()
            .gap(3.0)
            .items_end()
            .child(line(main, 12.0, color))
            .child(line(second, 8.5, p.faint)),
        Legend::Glyph(glyph) => super::mark(glyph, 16.0, color),
        Legend::Icon(path) => el().size(16.0, 16.0).shape(
            rune::Shape::new()
                .stroke_svg(path, 1.6, rune::LineCap::Round, color)
                .view_box(24.0, 24.0),
        ),
    }
}

fn key(p: &Palette, usage: u8, width: f32, rows: f32, current: Option<u8>, enabled: bool) -> El {
    let w = width * KEY_W + (width - 1.0) * KEY_GAP;
    let h = rows * KEY_H + (rows - 1.0) * KEY_GAP;
    if usage == 0 {
        return el().size(w, h);
    }
    let selected = current == Some(usage);
    let b = el()
        .key(format!("pick/{usage}"))
        .role("button")
        .label(kc::usage_name(usage))
        .help(kc::usage_name(usage))
        .focusable(enabled)
        .disabled(!enabled)
        .size(w, h)
        .center()
        .radius(5.0)
        .fill(if selected { p.accent } else { p.chip })
        .child(face(
            p,
            usage,
            w,
            (83..=99).contains(&usage),
            if enabled { p.text } else { p.faint },
        ));
    if enabled {
        b.hover_fill(if selected { p.accent } else { p.chip_hover })
            .on_press(move |s: &mut State| {
                s.ui.fn_menu = false;
                s.pick(u16::from(usage));
            })
    } else {
        b
    }
}

fn block(p: &Palette, rows: &[&[(u8, f32)]], current: Option<u8>, enabled: bool) -> El {
    let mut block = col().gap(KEY_GAP);
    for keys in rows {
        let mut line = row().gap(KEY_GAP);
        for &(usage, width) in *keys {
            line = line.child(key(p, usage, width, 1.0, current, enabled));
        }
        block = block.child(line);
    }
    block
}

/// The F13+ key above the navigation cluster and, while open, its list of F13 to F24.
fn more(p: &Palette, open: bool, current: Option<u8>, enabled: bool) -> El {
    let held = current.filter(|u| (104..=115).contains(u));
    let label = held.map_or("F13+".to_owned(), |u| format!("F{}", u - 91));
    let color = if enabled { p.text } else { p.faint };
    let toggle = row()
        .key("pick/more")
        .role("button")
        .label("F13 to F24")
        .focusable(enabled)
        .disabled(!enabled)
        .size(2.0 * KEY_W + KEY_GAP, KEY_H)
        .center()
        .gap(6.0)
        .radius(5.0)
        .fill(if held.is_some() { p.accent } else { p.chip })
        .child(
            text(label)
                .font(rune::TextStyle::new(11.0, 600.0))
                .color(color),
        )
        .child(
            el().size(8.0, 12.0).shape(
                rune::Shape::new()
                    .stroke_svg(
                        "M1 4.5 4 1.5 7 4.5M1 7.5 4 10.5 7 7.5",
                        1.2,
                        rune::LineCap::Round,
                        color,
                    )
                    .view_box(8.0, 12.0),
            ),
        );
    let toggle = if enabled {
        toggle
            .hover_fill(if held.is_some() {
                p.accent
            } else {
                p.chip_hover
            })
            .on_press(|s: &mut State| s.ui.fn_menu = !s.ui.fn_menu)
    } else {
        toggle
    };
    if !open || !enabled {
        return toggle;
    }
    let mut items = col()
        .key("pick/more-list")
        .gap(KEY_GAP)
        .padding(6.0)
        .radius(theme::RADIUS)
        .fill(p.raised)
        .border(1.0, p.line)
        .anchored("pick/more", rune::Side::Bottom, rune::Align::Start, 6.0);
    for line in [104u8..=107, 108..=111, 112..=115] {
        let mut keys = row().gap(KEY_GAP);
        for usage in line {
            keys = keys.child(key(p, usage, 1.0, 1.0, current, enabled));
        }
        items = items.child(keys);
    }
    el().child(toggle).child(
        el().raise()
            .child(
                el().key("pick/more-backdrop")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .anchored_backdrop("pick/more")
                    .on_press(|s: &mut State| s.ui.fn_menu = false),
            )
            .child(items),
    )
}

fn keys_tab(s: &State, p: &Palette, code: Option<u16>) -> El {
    let enabled = code.is_some();
    let (current, mods) = match code.map(kc::decode) {
        Some(Action::Key { usage, mods }) => (Some(usage), mods),
        _ => (None, 0),
    };
    let mut shortcut = row()
        .gap(6.0)
        .items_center()
        .child(
            text("Create a shortcut")
                .font(theme::STRONG)
                .color(if current.is_some() { p.text } else { p.faint }),
        )
        .child(el().w(2.0));
    for (flag, name, label, modifier) in [
        (kc::SHIFT, "Shift", "Shift", Modifier::Shift),
        (kc::CTRL, "Control", "CTRL", Modifier::Control),
        (kc::GUI, "OS", "OS", Modifier::Os),
        (kc::ALT, "Alt", "Alt", Modifier::Alt),
        (kc::ALTGR, "AltGr", "Alt Gr.", Modifier::Alt),
    ] {
        let can = current.is_some();
        let next = code.unwrap_or(0) ^ flag;
        let color = if can { p.text } else { p.faint };
        let word = |label: &str| text(label.to_owned()).font(theme::STRONG).color(color);
        let shown = match crate::platform::current().icon(modifier) {
            Some(glyph) if flag == kc::ALTGR => row()
                .gap(3.0)
                .items_center()
                .child(word("Right"))
                .child(super::mark(glyph, 18.0, color)),
            Some(glyph) => super::mark(glyph, 18.0, color),
            None => word(label),
        };
        shortcut = shortcut.child(super::controls::check_with(
            p,
            format!("mod/{name}"),
            name,
            shown,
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
                .child(
                    col()
                        .gap(KEY_GAP)
                        .child(more(p, s.ui.fn_menu, current, enabled))
                        .child(block(p, &NAVIGATION, current, enabled)),
                )
                .child(
                    row()
                        .gap(KEY_GAP)
                        .items_end()
                        .child(block(p, &NUMPAD, current, enabled))
                        .child(
                            col()
                                .gap(KEY_GAP)
                                .child(key(p, 86, 1.0, 1.0, current, enabled))
                                .child(key(p, 87, 1.0, 2.0, current, enabled))
                                .child(key(p, 88, 1.0, 2.0, current, enabled)),
                        ),
                ),
        );
    if !enabled {
        well = well.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(
                    el().px(22.0)
                        .py(12.0)
                        .radius(theme::CARD_RADIUS)
                        .fill(p.card)
                        .border(1.0, p.line)
                        .child(
                            text("Select a key in the keyboard above to start")
                                .font(theme::TITLE)
                                .color(p.text),
                        ),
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

/// A chip that shows a modifier as its symbol where its label names one.
fn modifier_chip(
    p: &Palette,
    key: String,
    label: &str,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let color = if !enabled {
        p.faint
    } else if selected {
        p.text
    } else {
        p.soft
    };
    match super::modifier(label, theme::BODY, color) {
        Some(shown) => super::controls::chip_with(p, key, label, shown, selected, enabled, action),
        None => chip(p, key, label, selected, enabled, action),
    }
}

fn layers_tab(kb: &Keyboard, p: &Palette, code: Option<u16>, tap_hold_chips: bool) -> El {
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
        oneshot = oneshot.child(
            modifier_chip(
                p,
                format!("pick/code/{target}"),
                &kc::usage_name(kc::FIRST_MODIFIER + n),
                code == Some(target),
                code.is_some(),
                move |s: &mut State| s.pick(target),
            )
            .help(kc::name(target)),
        );
    }
    let tap = code.and_then(kc::tap_usage);
    let plain = tap.map(u16::from);
    let mut hold_chips = row().gap(6.0).flex_wrap();
    for (index, name) in kc::TAP_HOLD_MODIFIERS {
        let target = tap.map(|t| kc::tap_hold_modifier(index, t));
        let on = target.is_some() && target == code;
        let next = if on { plain } else { target };
        hold_chips = hold_chips.child(modifier_chip(
            p,
            format!("taphold/mod/{index}"),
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
    for n in 0..layers.min(kc::TAP_HOLD_LAYERS) {
        let target = tap.map(|t| kc::tap_hold_layer(n, t));
        let on = target.is_some() && target == code;
        let next = if on { plain } else { target };
        hold_chips = hold_chips.child(chip(
            p,
            format!("taphold/layer/{n}"),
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
        // Where a key's own hold action is shown, that replaces these.
        .children(tap_hold_chips.then(|| {
            group(
                p,
                "Tap-hold",
                col()
                    .gap(8.0)
                    .child(text(hint).font(theme::BODY).color(p.soft))
                    .child(hold_chips),
            )
        }))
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
pub fn picker(s: &State, p: &Palette, code: Option<u16>) -> El {
    scoped(s, p, code, Scope::All)
}

pub fn scoped(s: &State, p: &Palette, code: Option<u16>, scope: Scope) -> El {
    tabbed(s, p, code, scope, None)
}

/// Panels the Layout Editor adds to the picker as tabs of their own.
pub struct Extras {
    pub colors: El,
    pub combos: Option<El>,
}

/// The picker with the Layout Editor's Combos and Colours tabs.
pub fn with_extras(s: &State, p: &Palette, code: Option<u16>, extras: Extras) -> El {
    tabbed(s, p, code, Scope::All, Some(extras))
}

fn tabbed(s: &State, p: &Palette, code: Option<u16>, scope: Scope, extras: Option<Extras>) -> El {
    let layout = extras.is_some();
    let (colors, combos) = extras.map_or((None, None), |e| (Some(e.colors), e.combos));
    let Some(kb) = s.ready() else { return el() };
    let shown = match (scope, s.ui.picker) {
        (Scope::Keys, _) => PickerTab::Keys,
        (Scope::Special, PickerTab::Keys | PickerTab::Colors | PickerTab::Combos) => {
            PickerTab::Layers
        }
        (_, PickerTab::Colors) if colors.is_none() => PickerTab::Keys,
        (_, PickerTab::Combos) if combos.is_none() => PickerTab::Keys,
        (_, tab) => tab,
    };
    let features = kb.layout.map(|l| l.features);
    let narrow = crate::ui::narrow();
    let mut tabs = if narrow {
        row().w_full().gap(2.0).scroll_x()
    } else {
        col().w(192.0).gap(2.0)
    };
    for tab in [
        PickerTab::Keys,
        PickerTab::Layers,
        PickerTab::Macros,
        PickerTab::Media,
        PickerTab::Mouse,
        PickerTab::Wireless,
        PickerTab::Combos,
        PickerTab::Colors,
    ] {
        let offered = match tab {
            PickerTab::Keys => scope != Scope::Special,
            PickerTab::Macros => features.is_none_or(|f| f.macros),
            PickerTab::Mouse => features.is_none_or(|f| f.mouse_keys),
            PickerTab::Wireless => features.is_none_or(|f| f.wireless),
            PickerTab::Colors => colors.is_some(),
            PickerTab::Combos => combos.is_some(),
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
                .min_w(if narrow { 0.0 } else { 192.0 })
                .gap(8.0)
                .items_center()
                .px(10.0)
                .h(if active { 40.0 } else { 36.0 })
                .radius(4.0)
                .fill(if active { p.well } else { p.well.alpha(0.0) })
                .hover_fill(p.well)
                .on_press(move |s: &mut State| {
                    if tab == PickerTab::Colors {
                        s.open_colors();
                    } else if tab == PickerTab::Combos {
                        s.open_combos();
                    } else {
                        s.ui.picker = tab;
                    }
                })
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
                                PickerTab::Media => {
                                    "M9 18V6l9-2v3M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0"
                                }
                                PickerTab::Mouse => "M7 9a5 5 0 0 1 10 0v6a5 5 0 0 1-10 0zM12 4v5",
                                PickerTab::Wireless => {
                                    "M4 10a12 12 0 0 1 16 0M7 13.5a7.5 7.5 0 0 1 10 0M10 17a3 3 0 0 1 4 0"
                                }
                                PickerTab::Combos => "M4 5h9v9H4zM11 10h9v9h-9z",
                                PickerTab::Colors => {
                                    "M12 3a9 9 0 1 0 0 18c1.2 0 1.8-1.4 1-2.3-.9-1 0-2.7 1.4-2.7H17a4 4 0 0 0 4-4c0-5-4-9-9-9zM7.5 12h.01M9.5 8h.01M14.5 8h.01"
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
        PickerTab::Layers => layers_tab(kb, p, code, !layout),
        PickerTab::Macros => {
            let list = numbered_tab(
                p,
                "Run a macro",
                "No macros yet.",
                kc::MACRO,
                kb.macros
                    .iter()
                    .map(crate::ui::pages::macros::summary)
                    .collect(),
                code,
            );
            // Macros are made and edited from the key that runs them.
            let runs = matches!(code.map(kc::decode), Some(Action::Macro(_)));
            col()
                .gap(16.0)
                .child(list)
                .children((layout && !s.picking_result()).then(|| {
                    row()
                        .gap(8.0)
                        .child(tool(
                            p,
                            "macro-new-here",
                            "New macro",
                            code.is_some(),
                            State::add_macro_here,
                        ))
                        .child(tool(
                            p,
                            "macro-edit",
                            "Edit macro",
                            runs,
                            State::edit_macro_here,
                        ))
                }))
        }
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
        PickerTab::Colors => col().children(colors),
        PickerTab::Combos => col().children(combos),
    };
    // The drawn keyboard does not wrap, so on a narrow screen it scrolls sideways.
    let content = content.key(format!("picker-tab-content/{shown:?}"));
    let content = if narrow && shown == PickerTab::Keys {
        row().w_full().scroll_x().child(content)
    } else {
        content
    };
    let mut shell = if narrow { col() } else { row() }
        .key("picker")
        .w_full()
        .min_h(HEIGHT)
        .gap(8.0);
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
                    .child(content),
            ),
    )
}
