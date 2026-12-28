//! The key picker: tabs of everything a key can do. It calls [`State::pick`] with a key code,
//! and the page decides what that code is assigned to.

use super::Icon;
use super::controls::{chip, field, outline, primary, primary_tool, tool};
use super::surface::heading;
use crate::app::{ChordDraft, Keyboard, State, panel::PickerLayout};
use crate::model::keycode::{self as kc, Action, Special};
use crate::platform::Modifier;
use crate::ui::components::controls::Scroll;
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerTab {
    #[default]
    Keys,
    Layers,
    Macros,
    Media,
    Mouse,
    Wireless,
    Chords,
    Colors,
}

impl PickerTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Keys => tr!("picker.keys_shortcuts"),
            Self::Layers => tr!("picker.layers_modifiers"),
            Self::Macros => tr!("picker.macros"),
            Self::Media => tr!("picker.media_led"),
            Self::Mouse => tr!("settings.mouse"),
            Self::Wireless => tr!("settings.wireless"),
            Self::Chords => tr!("settings.chords"),
            Self::Colors => tr!("picker.colors"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyGroup {
    #[default]
    Letters,
    Symbols,
    Function,
    Navigation,
    Numpad,
}

pub const COMPACT: f32 = 286.0;
pub const WIDTH: f32 = 1190.0;
const KEY_H: f32 = 28.0;
const KEY_GAP: f32 = 4.0;

const COLUMNS: f32 = 22.;
const FIXED_WIDTH: f32 =
    super::controls::GUTTER + 192. + 8. + 40. + 2. * 12. + (COLUMNS - 3.) * KEY_GAP;
const MIN_KEY_WIDTH: f32 = 25.;
pub const MIN_WIDTH: f32 = FIXED_WIDTH + COLUMNS * MIN_KEY_WIDTH;

pub fn compact() -> bool {
    crate::ui::room() < MIN_WIDTH
}

fn key_width() -> f32 {
    ((crate::ui::room() - FIXED_WIDTH) / COLUMNS)
        .floor()
        .clamp(MIN_KEY_WIDTH, 36.)
}

const FUNCTION_KEYS: &[(u8, f32)] = &[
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
];
const MODIFIERS: &[(u8, f32)] = &[
    (224, 1.25),
    (227, 1.25),
    (226, 1.25),
    (44, 6.25),
    (230, 1.25),
    (231, 1.25),
    (101, 1.25),
    (228, 1.25),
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
    if let Some((plain, shifted)) = crate::model::text::symbols(usage) {
        return Pair(plain, shifted);
    }
    match usage {
        40 => Icon("M19 6v7H6M10 9l-4 4 4 4"),
        42 if compact() => Icon("M3 12l6-7h12v14H9zM12 9l6 6M18 9l-6 6"),
        43 => Icon("M3 12h13M10 6l6 6-6 6M21 5v14"),
        44 => Icon("M5 10v4h14v-4"),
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
        224 => One("Ctrl"),
        225 => Icon("M12 4l8 9h-4.5v6h-7v-6H4z"),
        226 => glyph(Modifier::Alt).unwrap_or(One("Alt")),
        227 => One(crate::platform::current().super_key().short),
        _ => Name(kc::usage_label(usage).unwrap_or_default()),
    }
}

fn face(p: &Palette, usage: u8, width: f32, stacked: bool, color: rune::Color) -> El {
    let style = |size: f32| rune::TextStyle::new(size, 600.0);
    let fit = |text: &str, largest: f32| {
        if text.chars().count() <= 2 {
            return largest;
        }
        let measured = rune::text::measure(text, &[], style(largest), None).0;
        (largest * (width - 6.0) / measured.max(1.0)).clamp(6.5, largest)
    };
    let line = |label: &str, size: f32, color| super::key_label(label, style(size), color);
    match legend(usage) {
        Legend::One(label) => line(label, fit(label, 12.0), color),
        Legend::Name(label) => super::modifier(&label, style(12.), color)
            .unwrap_or_else(|| line(&label, fit(&label, 12.0), color)),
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
    let w = width * key_width() + (width - 1.0) * KEY_GAP;
    let h = rows * KEY_H + (rows - 1.0) * KEY_GAP;
    if usage == 0 {
        return el().size(w, h);
    }
    key_button(p, usage, current, enabled, w).size(w, h)
}

fn key_button(p: &Palette, usage: u8, current: Option<u8>, enabled: bool, w: f32) -> El {
    let selected = current == Some(usage);
    let b = el()
        .key(format!("pick/{usage}"))
        .role("button")
        .label(kc::usage_name(usage))
        .help(kc::usage_name(usage))
        .focusable(enabled)
        .disabled(!enabled)
        .center()
        .radius(5.0)
        .checked(selected)
        .fill(if selected { p.selected } else { p.chip })
        .child(face(
            p,
            usage,
            w,
            (83..=99).contains(&usage),
            if enabled { p.text } else { p.faint },
        ));
    let b = p.frame(b, if selected { p.accent } else { p.chip });
    if enabled {
        b.hover_fill(if selected { p.selected } else { p.chip_hover })
            .on_press(move |s: &mut State| {
                s.ui.fn_menu = false;
                let mods = s.ui.chord_result.map_or(0, |d| d.mods);
                s.pick(kc::key(usage, mods));
            })
    } else {
        b
    }
}

fn main_block(p: &Palette, layout: PickerLayout, current: Option<u8>, enabled: bool) -> El {
    let draw = |(usage, width)| key(p, usage, width, 1., current, enabled);
    let mut main = col().gap(KEY_GAP).child(
        row()
            .gap(KEY_GAP)
            .children(FUNCTION_KEYS.iter().copied().map(draw)),
    );
    let edges = [
        ((53, 1.), (42, 2.)),
        ((43, 1.5), (49, 1.5)),
        ((57, 1.75), (40, 2.25)),
        ((225, 2.25), (229, 2.75)),
    ];
    for ((left, right), keys) in edges.into_iter().zip(layout.rows) {
        let keys = keys.chars().map(|ch| {
            let (usage, _) = crate::model::text::usage(ch).expect("valid picker layout");
            draw((usage as u8, 1.))
        });
        main = main.child(
            row()
                .gap(KEY_GAP)
                .child(draw(left))
                .children(keys)
                .child(draw(right)),
        );
    }
    main.child(
        row()
            .gap(KEY_GAP)
            .children(MODIFIERS.iter().copied().map(draw)),
    )
}

#[test]
fn right_modifiers_keep_their_side_in_the_picker_and_editor() {
    let super_key = crate::platform::current().super_key().short;
    for (usage, key) in [
        (228, "Ctrl"),
        (229, "Shift"),
        (230, "Alt"),
        (231, super_key),
    ] {
        let expected = format!("R {key}");
        let Legend::Name(label) = legend(usage) else {
            panic!("missing right modifier label for {usage}");
        };
        assert_eq!(label, expected);
        assert_eq!(kc::action_label(usage.into()), expected);
        let index = usage - kc::FIRST_MODIFIER;
        assert_eq!(
            kc::describe(kc::tap_hold_modifier(index, 4)).caption(),
            expected
        );
        assert_eq!(
            kc::describe(kc::ONESHOT_MODIFIER + u16::from(index)).label,
            expected
        );
        assert!(kc::usage_name(usage).starts_with("Right "));
    }
    assert_eq!(kc::action_label(kc::RIGHT_ALT | 4), "R Alt+A");
}

#[test]
fn every_picker_layout_offers_the_same_usages() {
    let expected: Vec<_> = (4..=39)
        .chain(45..=48)
        .chain([51, 52, 54, 55, 56])
        .collect();
    for layout in PickerLayout::ALL {
        assert_eq!(layout.rows.map(str::len), [12, 12, 11, 10]);
        let mut usages: Vec<_> = layout
            .rows
            .into_iter()
            .flat_map(str::chars)
            .map(|ch| {
                let (usage, shifted) = crate::model::text::usage(ch).unwrap();
                assert!(!shifted);
                usage
            })
            .collect();
        usages.sort_unstable();
        assert_eq!(usages, expected, "{}", layout.name);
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
        .label(tr!("picker.f13_to_f24"))
        .focusable(enabled)
        .disabled(!enabled)
        .size(2.0 * key_width() + KEY_GAP, KEY_H)
        .center()
        .gap(6.0)
        .radius(5.0)
        .fill(if held.is_some() { p.selected } else { p.chip })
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
                p.selected
            } else {
                p.chip_hover
            })
            .on_press(|s: &mut State| s.ui.fn_menu = !s.ui.fn_menu)
    } else {
        toggle
    };
    let items = (open && enabled).then(|| {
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
        items
    });
    super::select::dropdown(toggle, items, |s| s.ui.fn_menu = false)
}

fn layout_selector(s: &State, p: &Palette) -> El {
    let current = s.manager.picker_layout;
    let width = if compact() {
        124.
    } else {
        4. * key_width() + 3. * KEY_GAP
    };
    let trigger = row()
        .key("picker-layout")
        .role("button")
        .label(tr!(
            "picker.picker_layout_current_name",
            current_name = current.name
        ))
        .help(tr!("picker.change_the_layout_of_this_picker"))
        .focusable(true)
        .size(width, if compact() { 38. } else { KEY_H })
        .px(10.)
        .items_center()
        .justify_between()
        .radius(5.)
        .fill(p.chip)
        .hover_fill(p.chip_hover)
        .child(text(current.name).font(theme::TOOL).color(p.text))
        .child(
            el().size(14., 14.).shape(
                rune::Shape::new()
                    .stroke_svg("M2 4l5 5 5-5", 1.5, rune::LineCap::Round, p.soft)
                    .view_box(14., 14.),
            ),
        )
        .on_press(|s: &mut State| s.ui.layout_menu = !s.ui.layout_menu);
    let items = s.ui.layout_menu.then(|| {
        col()
            .w(width)
            .gap(2.)
            .padding(4.)
            .radius(theme::RADIUS)
            .fill(p.raised)
            .border(1., p.line)
            .anchored(
                "picker-layout",
                rune::Side::Bottom,
                rune::Align::Start,
                KEY_GAP,
            )
            .children(PickerLayout::ALL.into_iter().map(|layout| {
                chip(
                    p,
                    format!("picker-layout/{}", layout.name),
                    layout.name,
                    current == layout,
                    true,
                    move |s| s.set_picker_layout(layout),
                )
                .role("option")
                .w_full()
            }))
    });
    super::select::dropdown(trigger, items, |s| s.ui.layout_menu = false)
}

fn touch_keys(s: &State, p: &Palette, current: Option<u8>, enabled: bool) -> El {
    let layout = s.manager.picker_layout;
    let mut panel = col().w_full().gap(6.);
    let selector = || {
        row()
            .items_center()
            .justify_between()
            .child(
                text(if enabled {
                    tr!("picker.key_layout")
                } else {
                    tr!("picker.select_a_key")
                })
                .font(theme::TOOL)
                .color(p.soft),
            )
            .child(layout_selector(s, p))
    };
    if !enabled {
        panel = panel.child(selector());
    }
    let mut groups = el().equal_columns(5).gap(4.);
    for (group, label, title) in [
        (KeyGroup::Letters, "ABC", tr!("picker.letters")),
        (KeyGroup::Symbols, "123", tr!("picker.numbers_and_symbols")),
        (
            KeyGroup::Function,
            tr!("picker.fn"),
            tr!("picker.function_keys"),
        ),
        (
            KeyGroup::Navigation,
            tr!("picker.nav"),
            tr!("picker.navigation"),
        ),
        (
            KeyGroup::Numpad,
            tr!("picker.pad"),
            tr!("picker.number_pad"),
        ),
    ] {
        groups = groups.child(
            chip(
                p,
                format!("key-group/{group:?}"),
                label,
                s.ui.key_group == group,
                true,
                move |s| s.ui.key_group = group,
            )
            .px(0.)
            .h(36.)
            .center()
            .label(title)
            .help(title),
        );
    }
    panel = panel.child(groups);
    let usage = |ch| {
        crate::model::text::usage(ch)
            .expect("valid picker layout")
            .0 as u8
    };
    let keys = |columns: usize, codes: &[u8]| {
        let gap = if columns == 10 && crate::ui::room() < 300. {
            1.
        } else {
            3.
        };
        let w = (crate::ui::room() - 24.) / columns as f32 - gap;
        el().w_full()
            .equal_columns(columns)
            .gap(gap)
            .children(codes.iter().map(|&code| {
                if code == 0 {
                    el()
                } else {
                    key_button(p, code, current, enabled, w).min_w(0.).h(38.)
                }
            }))
    };
    match s.ui.key_group {
        KeyGroup::Letters => {
            let letters: Vec<_> = layout.rows[1..]
                .iter()
                .flat_map(|r| r.chars().take(10))
                .map(usage)
                .collect();
            panel = panel
                .child(keys(10, &letters))
                .child(keys(7, &[224, 225, 226, 227, 44, 42, 40]))
                .child(keys(8, &[41, 43, 57, 228, 229, 230, 231, 101]));
        }
        KeyGroup::Symbols => {
            let symbols: Vec<_> = layout.rows[0]
                .chars()
                .chain(layout.rows[1..].iter().flat_map(|r| r.chars().skip(10)))
                .map(usage)
                .chain([53, 49])
                .collect();
            panel = panel
                .child(keys(5, &symbols[..10]))
                .child(keys(7, &symbols[10..]));
        }
        KeyGroup::Function => {
            panel = panel.child(keys(6, &(58..=69).chain(104..=115).collect::<Vec<_>>()));
        }
        KeyGroup::Navigation => {
            panel = panel.child(keys(
                3,
                &[70, 71, 72, 73, 74, 75, 76, 77, 78, 0, 82, 0, 80, 81, 79],
            ));
        }
        KeyGroup::Numpad => {
            let tall = |code, start| {
                key_button(p, code, current, enabled, 60.)
                    .grid_place(3, 1, start, 2)
                    .h(79.)
            };
            panel = panel.child(
                keys(4, &[83, 84, 85, 86, 95, 96, 97, 92, 93, 94, 89, 90, 91, 99])
                    .child(tall(87, 1))
                    .child(tall(88, 3))
                    .child(
                        key_button(p, 98, current, enabled, 100.)
                            .grid_place(0, 2, 4, 1)
                            .h(38.),
                    ),
            );
        }
    }
    if enabled {
        panel = panel.child(selector());
    }
    panel
}

fn key_grid(s: &State, p: &Palette, current: Option<u8>, enabled: bool) -> El {
    if compact() {
        return touch_keys(s, p, current, enabled);
    }
    let mut well = col()
        .px(10.)
        .py(10.)
        .radius(theme::RADIUS)
        .fill(p.raised.alpha(0.6))
        .child(
            row()
                .gap(12.0)
                .justify_center()
                .flex_wrap()
                .child(main_block(p, s.manager.picker_layout, current, enabled))
                .child(
                    col()
                        .gap(KEY_GAP)
                        .child(more(p, s.ui.fn_menu, current, enabled))
                        .child(block(p, &NAVIGATION, current, enabled)),
                )
                .child(
                    col().gap(KEY_GAP).child(layout_selector(s, p)).child(
                        row()
                            .gap(KEY_GAP)
                            .child(block(p, &NUMPAD, current, enabled))
                            .child(
                                col()
                                    .gap(KEY_GAP)
                                    .child(key(p, 86, 1.0, 1.0, current, enabled))
                                    .child(key(p, 87, 1.0, 2.0, current, enabled))
                                    .child(key(p, 88, 1.0, 2.0, current, enabled)),
                            ),
                    ),
                ),
        );
    if !enabled {
        let hint = col()
            .gap(10.)
            .items_center()
            .px(18.)
            .py(12.)
            .radius(theme::CARD_RADIUS)
            .fill(p.card)
            .border(1., p.line)
            .child(
                text(tr!("picker.select_a_key_above_to_start"))
                    .font(theme::TITLE)
                    .color(p.text),
            );
        let overlay = el().pin(Some(0.), Some(44.), Some(0.), Some(44.));
        well = well.child(overlay.center().child(hint));
    }
    well
}

pub fn macro_keys(s: &State, p: &Palette) -> El {
    key_grid(s, p, None, true)
}

fn keys_tab(s: &State, p: &Palette, code: Option<u16>) -> El {
    let enabled = code.is_some();
    let (current, mods) = match code.map(kc::decode) {
        Some(Action::Key { usage, mods }) => (Some(usage), mods),
        _ => (None, 0),
    };
    let mods = s.ui.chord_result.map_or(mods, |d| d.mods);
    let can = current.is_some() || s.picking_result();
    let room = crate::ui::room();
    let touch = compact();
    let mut shortcut = if touch {
        el().w_full().equal_columns(5).gap(4.)
    } else {
        row().gap(6.).items_center()
    };
    if room >= 1040. {
        shortcut = shortcut
            .child(
                text(if s.picking_result() {
                    tr!("picker.modifiers")
                } else {
                    tr!("picker.create_a_shortcut")
                })
                .font(theme::STRONG)
                .color(if can { p.text } else { p.faint }),
            )
            .child(el().w(2.0));
    }
    let font = if room < 388. {
        theme::SMALL
    } else {
        theme::STRONG
    };
    let super_key = crate::platform::current().super_key();
    for (flag, name, label, modifier) in [
        (kc::SHIFT, "Shift", "Shift", Modifier::Shift),
        (kc::CTRL, "Control", "Ctrl", Modifier::Control),
        (kc::GUI, super_key.name, super_key.short, Modifier::Os),
        (kc::ALT, "Alt", "Alt", Modifier::Alt),
        (
            kc::RIGHT_ALT,
            "Right Alt",
            kc::RIGHT_ALT_LABEL,
            Modifier::Alt,
        ),
    ] {
        let next = code.unwrap_or(0) ^ flag;
        let color = if can { p.text } else { p.faint };
        let word = |label: &str| text(label.to_owned()).font(font).color(color);
        let shown = match crate::platform::current().icon(modifier) {
            Some(glyph) if flag == kc::RIGHT_ALT => row()
                .gap(3.0)
                .items_center()
                .child(word("R"))
                .child(super::mark(glyph, 18.0, color)),
            Some(glyph) => super::mark(glyph, 18.0, color),
            None => word(label),
        };
        let toggle = move |s: &mut State| {
            if let Some(draft) = &mut s.ui.chord_result {
                if current.is_none() {
                    draft.base = kc::NO_KEY;
                }
                draft.mods ^= flag;
                draft.listening = false;
            } else {
                s.pick(next);
            }
        };
        let id = format!("mod/{name}");
        let on = mods & flag != 0;
        shortcut = shortcut.child(if touch {
            super::controls::chip_with(p, id, name, shown, on, can, toggle)
                .px(0.)
                .h(40.)
                .center()
        } else {
            super::controls::check_with(p, id, name, shown, on, can, toggle)
        });
    }
    let basics = row()
        .flex_wrap()
        .max_w_full()
        .gap(6.0)
        .items_center()
        .child(
            chip(
                p,
                "pick/none",
                tr!("keycode.no_key"),
                code == Some(kc::NO_KEY),
                enabled,
                |s| s.pick(kc::NO_KEY),
            )
            .h(36.)
            .center(),
        )
        .child(
            chip(
                p,
                "pick/transparent",
                tr!("keycode.transparent"),
                code == Some(kc::TRANSPARENT),
                enabled,
                |s| s.pick(kc::TRANSPARENT),
            )
            .h(36.)
            .center(),
        )
        .child(el().w(1.0).h(28.0).mx(6.0).fill(p.line));
    let open = s.ui.custom_open;
    let basics = if open {
        basics
            .child(field(
                p,
                "custom-code",
                tr!("picker.key_code"),
                &s.ui.custom_code,
                78.0,
                |s: &mut State| &mut s.ui.custom_code,
                State::apply_custom_code,
            ))
            .child(tool(
                p,
                "custom-code-set",
                tr!("picker.set_code"),
                enabled,
                State::apply_custom_code,
            ))
    } else {
        basics
    };
    let basics = basics.child(
        el().key("custom-toggle")
            .role("button")
            .label(tr!("picker.key_code"))
            .help(tr!("picker.set_a_raw_key_code"))
            .focusable(true)
            .size(36.0, 36.0)
            .center()
            .radius(theme::RADIUS)
            .fill(if open { p.selected } else { p.chip })
            .hover_brightness(if p.dark { 1.15 } else { 0.9 })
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
    let well = key_grid(s, p, current, enabled);
    if touch {
        return col().gap(8.).child(well).child(shortcut).child(basics);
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

fn group(p: &Palette, title: &str, chips: El) -> El {
    col()
        .max_w_full()
        .gap(8.0)
        .child(heading(p, title))
        .child(chips)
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
        let mut line = super::controls::layer_grid(count, 6.);
        for n in 0..count {
            let target = base + u16::from(n);
            line = line.child(super::controls::layer_button(code_chip(
                p,
                &(u16::from(n) + 1).to_string(),
                format!("{}: {}", kc::name(target), kb.layer_title(n)),
                target,
                code,
            )));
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
                &kc::usage_label(kc::FIRST_MODIFIER + n).unwrap(),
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
    for (index, name) in kc::tap_hold_modifiers() {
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
            &tr!("picker.layer_number", number = n + 1),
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
        Some(usage) => tr!(
            "picker.key_on_tap_and_when_held",
            key = kc::usage_name(usage)
        ),
        None => tr!("picker.assign_an_ordinary_key_first_then_choose").into(),
    };
    (if crate::ui::narrow() {
        col().w_full()
    } else {
        row().flex_wrap()
    })
    .gap(16.0)
    .child(group(
        p,
        tr!("picker.layer_shift_while_held"),
        numbered(kc::LAYER_SHIFT, layers),
    ))
    .child(group(
        p,
        tr!("picker.move_to_layer"),
        numbered(kc::LAYER_LOCK, layers),
    ))
    .child(group(
        p,
        tr!("picker.toggle_layer"),
        numbered(kc::LAYER_TOGGLE, layers),
    ))
    .child(group(
        p,
        tr!("picker.one_shot_layer"),
        numbered(kc::ONESHOT_LAYER, layers.min(kc::ONESHOT_LAYERS)),
    ))
    .children(
        kb.supports_setting(keyboard_settings::Field::CapsWordEnabled)
            .then(|| {
                group(
                    p,
                    tr!("picker.other"),
                    row().child(code_chip(
                        p,
                        tr!("picker.caps_word"),
                        kc::name(kc::CAPS_WORD),
                        kc::CAPS_WORD,
                        code,
                    )),
                )
            }),
    )
    .child(group(p, tr!("picker.one_shot_modifier"), oneshot))
    // Where a key's own hold action is shown, that replaces these.
    .children(tap_hold_chips.then(|| {
        group(
            p,
            tr!("picker.tap_hold"),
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

fn special_icon(p: &Palette, special: &Special, selected: bool) -> El {
    let path = match (special.top, special.label) {
        ("Media", "Play") => "M4 5v14l9-7zM16 6v12M20 6v12",
        ("Media", "Stop") => "M6 6h12v12H6z",
        ("Media", "Prev") => "M6 5v14M18 5 8 12l10 7z",
        ("Media", "Next") => "M18 5v14M6 5l10 7-10 7z",
        ("Media", "Shuf") => {
            "M3 6h3c6 0 6 12 12 12h3l-3-3M21 18l-3 3M3 18h3q2 0 4-3M14 9q2-3 4-3h3l-3-3M21 6l-3 3"
        }
        ("Media", "Mute") => "M3 9h4l5-4v14l-5-4H3zM16 10l5 5M21 10l-5 5",
        ("Media", "Vol-") => "M3 9h4l5-4v14l-5-4H3zM16 12h6",
        ("Media", "Vol+") => "M3 9h4l5-4v14l-5-4H3zM16 12h6M19 9v6",
        ("LED", "Dim" | "Hue−") => "M5 12h14",
        ("LED", "Bright" | "Hue+") => "M5 12h14M12 5v14",
        ("LED", "Layers") => Icon::Layers.path(),
        ("LED", "Solid" | "Red" | "Green" | "Blue") => {
            "M12 3C7 10 5 12 5 15a7 7 0 0 0 14 0c0-3-2-5-7-12Z"
        }
        ("Audio" | "Music", _) => Icon::Media.path(),
        ("LED", "Toggle") => "M9 17q0-2-2-4a7 7 0 1 1 10 0q-2 2-2 4zM10 21h4",
        ("LED", "Prev") => "M10 6l-6 6 6 6M5 12h15",
        ("LED", "Next") => "M14 6l6 6-6 6M19 12H4",
        (_, "Overlay") => Icon::Layers.path(),
        (_, "Flash") => "M14 2 4 14h7l-1 8 10-13h-7z",
        ("Browser", "Back") => "M10 6l-6 6 6 6M5 12h15",
        ("Media", "Eject") => "M4 14l8-10 8 10zM4 18h16",
        ("App", "Calc") => "M5 3h14v18H5zM8 7h8M9 12h.1M15 12h.1M9 16h.1M15 16h.1",
        ("App", "Camera") => "M2 7h6l2-3h4l2 3h6v13H2zM16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
        ("Screen", "Dim") => "M3 5h18v12H3zM8 21h8M9 11h6",
        ("Screen", "Bright") => "M3 5h18v12H3zM8 21h8M9 11h6M12 8v6",
        ("System", "Sleep") => "M20 14A9 9 0 0 1 10 3a9 9 0 1 0 10 11",
        ("System", "Power") => "M12 2v10M7 5a9 9 0 1 0 10 0",
        ("Click", _) | ("Mouse", "Back" | "Fwd") => Icon::Mouse.path(),
        ("Mouse", "Up") | ("Scroll", "Up") => "M6 10l6-6 6 6M12 4v16",
        ("Mouse", "Down") | ("Scroll", "Down") => "M6 14l6 6 6-6M12 20V4",
        ("Mouse", "Left") | ("Scroll", "Left") => "M10 6l-6 6 6 6M5 12h15",
        ("Mouse", "Right") | ("Scroll", "Right") => "M14 6l6 6-6 6M19 12H4",
        ("Batt", "Level") => "M3 7h15v10H3zM18 10h3v4h-3M7 10v4M11 10v4",
        ("", "Bluetooth") => super::BLUETOOTH_ICON,
        _ => return el(),
    };
    let ink = if selected {
        p.on_selected
    } else {
        match special.top {
            "Media" | "Music" | "Audio" => Icon::Media.ink(p),
            "LED" => match special.label {
                "Red" => p.bad,
                "Green" => p.battery_full,
                "Blue" => Icon::Wireless.ink(p),
                _ => Icon::Lighting.ink(p),
            },
            "Batt" | "Click" => Icon::Battery.ink(p),
            "Screen" | "Browser" | "Scroll" | "" => Icon::Wireless.ink(p),
            _ => p.accent_soft,
        }
    };
    super::icons::line(path, ink, 18.)
}

fn specials(
    p: &Palette,
    title: &str,
    list: impl IntoIterator<Item = &'static Special>,
    code: Option<u16>,
) -> El {
    let grid = super::controls::tile_grid(list.into_iter().map(|special| {
        let target = special.code;
        let selected = code.is_some_and(|key| kc::same_action(key, target));
        let label = match (special.top, special.label) {
            ("", "Flash") => tr!("picker.flash"),
            ("Batt", "Level") => tr!("picker.battery_level"),
            ("", "Bluetooth") => "",
            ("Screen", "Dim") => tr!("picker.dim_screen"),
            ("Screen", "Bright") => tr!("picker.brighten_screen"),
            _ => kc::special_name(special),
        };
        super::controls::tile(
            p,
            format!("pick/code/{target}"),
            label,
            special_icon(p, special, selected),
            selected,
            code.is_some(),
            move |s| s.pick(target),
        )
        .label(kc::special_name(special))
        .help(if target == hid_reports::names::OVERLAY {
            tr!("picker.tap_to_toggle_overlay_in_the_desktop")
        } else {
            kc::special_name(special)
        })
    }));
    if crate::ui::room() >= 920. {
        row()
            .w_full()
            .gap(8.)
            .child(heading(p, title).w(56.).pt(10.))
            .child(grid.flex_basis(0.).grow(1.).min_w(0.))
    } else {
        group(p, title, grid)
    }
}

/// A short description of what a list of key codes does, for chips and previews.
pub fn summary(codes: impl Iterator<Item = u16>) -> String {
    let parts: Vec<String> = codes
        .filter(|&c| c > 1)
        .take(4)
        .map(|c| kc::describe(c).compact())
        .collect();
    if parts.is_empty() {
        tr!("picker.empty").into()
    } else {
        parts.join(" ")
    }
}

/// Which tabs a picker offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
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
    pub colors: Option<El>,
    pub chords: Option<El>,
}

/// The picker with the Layout Editor's Chords and Colors tabs.
pub fn with_extras(s: &State, p: &Palette, code: Option<u16>, extras: Extras) -> El {
    tabbed(s, p, code, Scope::All, Some(extras))
}

fn chord_result(p: &Palette, index: usize, draft: ChordDraft) -> El {
    let preview = if draft.listening {
        tr!("picker.press_a_shortcut").into()
    } else if draft.base != kc::NO_KEY {
        kc::action_label(draft.code())
    } else if draft.mods == 0 {
        tr!("picker.choose_a_key").into()
    } else {
        let mut parts: Vec<_> = kc::modifiers()
            .into_iter()
            .filter(|(flag, ..)| draft.mods & flag != 0)
            .map(|(_, name, _)| name)
            .collect();
        parts.push("…");
        parts.join(" + ")
    };
    let summary = col()
        .shrink()
        .min_w(0.)
        .gap(5.)
        .child(
            text(tr!("picker.chord_number_result", number = index + 1))
                .font(theme::SMALL)
                .color(p.soft),
        )
        .child(
            text(preview.clone())
                .key("chord-preview")
                .font(theme::STRONG)
                .color(p.text)
                .truncate()
                .help(preview),
        );
    let record = chip(
        p,
        "chord-record",
        if draft.listening {
            tr!("picker.stop_listening")
        } else {
            tr!("picker.type_shortcut")
        },
        draft.listening,
        true,
        State::toggle_capture,
    )
    .center()
    .on_focus_within_change(|s: &mut State, within, _| {
        if !within {
            s.stop_capture();
        }
    })
    .help(tr!("picker.press_the_shortcut_once_esc_stops_listening"));
    let content = if compact() {
        row()
            .gap(6.)
            .items_center()
            .child(summary.grow(1.))
            .child(record)
    } else {
        col().gap(5.).child(summary).child(record.w_full())
    };
    col()
        .key("chord-picking")
        .w_full()
        .gap(5.)
        .px(8.)
        .py(8.)
        .radius(theme::RADIUS)
        .fill(p.card)
        .child(content)
        .child(
            row()
                .gap(6.)
                .child(
                    outline(
                        p,
                        "chord-pick-cancel",
                        tr!("picker.cancel"),
                        true,
                        State::open_chords,
                    )
                    .px(8.)
                    .h(30.)
                    .grow(1.),
                )
                .child(
                    primary(
                        p,
                        "chord-apply",
                        tr!("picker.apply"),
                        draft.can_apply(),
                        State::apply_chord_result,
                    )
                    .px(8.)
                    .h(30.)
                    .grow(1.),
                ),
        )
}

fn tabbed(s: &State, p: &Palette, code: Option<u16>, scope: Scope, extras: Option<Extras>) -> El {
    let layout = extras.is_some();
    let height = if layout { COMPACT } else { 216. };
    let (colors, chords) = extras.map_or((None, None), |e| (e.colors, e.chords));
    let Some(kb) = s.ready() else { return el() };
    let features = kb.features();
    let picking = layout && s.picking_result();
    let offered = |tab| match tab {
        PickerTab::Keys => scope != Scope::Special,
        PickerTab::Macros => features.macros,
        PickerTab::Mouse => features.mouse,
        PickerTab::Wireless => features.bluetooth,
        PickerTab::Colors => colors.is_some() && !picking,
        PickerTab::Chords => chords.is_some() && !picking,
        _ => true,
    };
    let shown = if offered(s.ui.picker) {
        s.ui.picker
    } else if scope == Scope::Special {
        PickerTab::Layers
    } else {
        PickerTab::Keys
    };
    let narrow = compact();
    let all = [
        PickerTab::Keys,
        PickerTab::Layers,
        PickerTab::Macros,
        PickerTab::Media,
        PickerTab::Mouse,
        PickerTab::Wireless,
        PickerTab::Chords,
        PickerTab::Colors,
    ];
    let count = all.iter().filter(|&&t| offered(t)).count();
    let columns = if crate::ui::room() < count as f32 * 80. {
        count.div_ceil(2)
    } else {
        count
    };
    let mut tabs = if narrow {
        el().w_full().equal_columns(columns).gap(4.)
    } else {
        col().w(192.0).gap(2.0)
    };
    let tab_height = if picking {
        (height - 146.) / 6.
    } else {
        (height - 14.) / 8.
    };
    for tab in all {
        if !offered(tab) {
            continue;
        }
        let title = match tab {
            PickerTab::Media if !features.lighting => tr!("picker.media"),
            _ => tab.title(),
        };
        let active = shown == tab;
        let icon = match tab {
            PickerTab::Keys => Icon::Keyboard,
            PickerTab::Layers => Icon::Layers,
            PickerTab::Macros => Icon::Macros,
            PickerTab::Media => Icon::Media,
            PickerTab::Mouse => Icon::Mouse,
            PickerTab::Wireless => Icon::Wireless,
            PickerTab::Chords => Icon::Chords,
            PickerTab::Colors => Icon::Colors,
        };
        let key = format!("picker-tab/{tab:?}");
        let button = if narrow {
            let short = match tab {
                PickerTab::Keys => tr!("picker.keys"),
                PickerTab::Layers => tr!("picker.layers"),
                PickerTab::Media => tr!("picker.media"),
                _ => title,
            };
            super::controls::compact_tab(
                p,
                key,
                title,
                short,
                icon,
                active,
                crate::ui::room() / columns as f32,
            )
        } else {
            super::controls::tab(p, key, title, active, icon)
                .min_w(192.)
                .h(tab_height.min(38.))
        };
        tabs = tabs.child(button.on_press(move |s: &mut State| {
            s.stop_capture();
            if tab == PickerTab::Colors {
                s.open_colors();
            } else if tab == PickerTab::Chords {
                s.open_chords();
            } else {
                s.ui.picker = tab;
            }
        }));
    }
    let assigning_key = layout && !picking && !s.ui.macro_open;
    let show_download = assigning_key && cfg!(target_arch = "wasm32");
    let system = kc::SYSTEM.iter().filter(|special| {
        assigning_key
            || !matches!(
                special.code,
                hid_reports::names::BOOTLOADER | hid_reports::names::OVERLAY
            )
    });
    let content = match shown {
        PickerTab::Keys => keys_tab(s, p, code),
        PickerTab::Layers => layers_tab(kb, p, code, !layout && features.multi),
        PickerTab::Macros => {
            let list = numbered_tab(
                p,
                if layout {
                    tr!("picker.assign_a_macro")
                } else {
                    tr!("picker.run_a_macro")
                },
                tr!("picker.no_macros_yet"),
                kc::MACRO,
                kb.macros
                    .iter()
                    .map(crate::ui::pages::macros::summary)
                    .collect(),
                code,
            );
            let runs = matches!(code.map(kc::decode), Some(Action::Macro(_)));
            col()
                .gap(16.0)
                .child(list)
                .children((layout && !s.picking_result()).then(|| {
                    row()
                        .flex_wrap()
                        .gap(8.)
                        .child(primary_tool(
                            p,
                            "macro-create",
                            tr!("picker.new_macro"),
                            State::new_macro,
                        ))
                        .child(if runs {
                            tool(
                                p,
                                "macro-edit",
                                tr!("picker.edit_macro"),
                                true,
                                State::edit_macro_here,
                            )
                        } else {
                            tool(
                                p,
                                "macro-manage",
                                tr!("picker.manage_macros"),
                                !kb.macros.is_empty(),
                                State::open_macros,
                            )
                        })
                }))
        }
        PickerTab::Media => col()
            .gap(if show_download { 6. } else { 12. })
            .child(specials(p, tr!("picker.media"), kc::MEDIA, code))
            .children(
                features
                    .lighting
                    .then(|| specials(p, tr!("settings.lighting"), kc::LED, code)),
            )
            .children(
                features
                    .audio
                    .then(|| specials(p, tr!("picker.audio"), kc::AUDIO, code)),
            )
            .children(show_download.then(|| super::controls::overlay_hint(s, p)))
            .child(specials(p, tr!("picker.system"), system, code)),
        PickerTab::Mouse => col()
            .gap(12.0)
            .child(specials(p, tr!("picker.buttons"), kc::MOUSE_BUTTONS, code))
            .child(specials(p, tr!("settings.mouse"), kc::MOUSE_MOVE, code))
            .child(specials(p, tr!("picker.scroll"), kc::MOUSE_WHEEL, code)),
        PickerTab::Wireless => col()
            .gap(12.)
            .child(specials(p, tr!("settings.wireless"), kc::WIRELESS, code))
            .child(super::surface::note(
                p,
                tr!("picker.assign_bluetooth_to_a_key_press_it"),
            ))
            .children(kb.has_battery().then(|| {
                super::surface::note(p, tr!("picker.check_battery_levels_on_home_or_in"))
            })),
        PickerTab::Colors => col().children(colors),
        PickerTab::Chords => col().children(chords),
    };
    let content = content.key(format!("picker-tab-content/{shown:?}"));
    let mut shell = if narrow { col() } else { row() }
        .key("picker")
        .w_full()
        .min_h(height)
        .gap(8.0);
    if let Some(draft) = s.ui.chord_result.filter(|_| picking) {
        let column = if narrow {
            col().w_full()
        } else {
            col().w(192.)
        };
        tabs = column
            .gap(6.)
            .child(chord_result(p, s.ui.chord, draft))
            .child(tabs);
        shell = shell
            .on_key_preview(|s: &mut State, event, _| s.capturing_chord() && s.record_key(event))
            .on_escape(|s: &mut State, _| s.escape_chord_result());
    }
    let body = col()
        .key("picker-content")
        .px(if narrow { 6. } else { 10. })
        .py(if narrow { 8. } else { 14. })
        .child(content);
    let card = col().radius(theme::RADIUS).fill(p.card);
    let card = if narrow {
        card.child(body)
    } else {
        card.grow(1.)
            .shrink()
            .h_full()
            .child(body.grow(1.).min_h(0.).vertical(p))
    };
    shell.child(tabs).child(card)
}
