//! The keyboard drawn from its manifest: one keycap per physical key, placed and rotated as the
//! `keyboard.toml` layout says.

mod drag;
pub use drag::{KeyDrag, drag_preview};

use super::LabelInk;
use crate::app::State;
use crate::model::keycode::Legend;
use crate::ui::theme::Palette;
use keycap_geometry as outline;
use rune::{Color, El, Shape, TextStyle, col, el};

#[derive(Clone)]
pub struct ChordBadge {
    pub label: String,
    pub help: String,
    pub editing: bool,
}

#[derive(Clone, Default)]
pub struct Face {
    pub legend: Legend,
    pub preview: bool,
    pub chord: Option<ChordBadge>,
    pub ring: Option<Color>,
    pub dimmed: bool,
    /// A second highlight, such as the members of a chord.
    pub marked: bool,
    /// The color of the key's LED on this layer, when it is lit.
    pub led: Option<[u8; 3]>,
}

fn legend_line(label: &str, size: f32, room: f32, ink: LabelInk) -> El {
    if label == "Bluetooth" {
        return ink.icon(
            super::BLUETOOTH_ICON,
            [24., 24.],
            (size * 1.4).min(room),
            Some(2.),
        );
    }
    let mut font = TextStyle::new(size, 600.0);
    if let Some(icon) = super::modifier(label, font, ink) {
        return icon;
    }
    if label.chars().count() > 2 {
        let width = rune::text::measure(label, &[], font, None).0;
        if width > room {
            font.size *= room / width;
        }
    }
    if let Some((word @ ("Mouse" | "Scroll"), rest)) = label.split_once(' ')
        && let Some(arrow @ ('↑' | '↓' | '←' | '→')) = rest.chars().next()
    {
        let mut line = rune::row()
            .items_center()
            .gap(font.size * 0.14)
            .child(super::key_label(word, font, ink))
            .child(super::key_label(&arrow.to_string(), font, ink));
        if rest.ends_with('/') {
            line = line.child(super::key_label("/", font, ink));
        }
        return line;
    }
    super::key_label(label, font, ink)
}

fn cap(
    p: &Palette,
    face: &Face,
    outline_pts: &[[f32; 2]],
    turn: f32,
    legend_angle: f32,
    unit: f32,
) -> El {
    let px = unit / 66.0;
    let (w, h) = outline_pts.iter().fold((0.0f32, 0.0f32), |(w, h), q| {
        (w.max(q[0] * unit), h.max(q[1] * unit))
    });
    let mut scaled: Vec<[f32; 2]> = outline_pts
        .iter()
        .map(|q| [q[0] * unit, q[1] * unit])
        .collect();
    let (sin, cos) = turn.to_radians().sin_cos();
    // Rune's CPU painter cannot rotate a subtree containing text.
    let (lift, legend_angle) = if p.cpu {
        for [x, y] in &mut scaled {
            let (dx, dy) = (*x - w / 2., *y - h / 2.);
            *x = w / 2. + dx * cos - dy * sin;
            *y = h / 2. + dx * sin + dy * cos;
        }
        ([0., -4. * px], 0.)
    } else {
        ([-sin * 4.0 * px, -cos * 4.0 * px], legend_angle)
    };
    let base = outline::inset(&scaled, unit * outline::GAP / 2.0);
    let top: Vec<[f32; 2]> = outline::inset(&base, 4.0 * px)
        .iter()
        .map(|q| [q[0] + lift[0], q[1] + lift[1]])
        .collect();
    // A lit key takes its LED's color on its face, as the keyboard shows it. A held or chord
    // key takes the highlight instead, so it stands out on any layer. A selected key keeps its
    // face and gains a ring.
    let led = face.led.filter(|_| !face.marked);
    let (top_fill, base_fill, line, width) = if face.marked {
        (p.accent, p.key_base, p.text, 2.5)
    } else if let Some([r, g, b]) = led {
        let lit = rune::Color::srgb_u8(r, g, b).mix(p.key_base, 0.1);
        let dark = p.shadow;
        let edge = if p.dark {
            lit.mix(dark, 0.25)
        } else {
            lit.mix(p.key_base, 0.78)
        };
        (lit, lit.mix(dark, 0.45), edge, 1.5)
    } else {
        (p.key, p.key_base, p.key_line, 1.5)
    };
    let led = led.map(|[r, g, b]| rune::Color::srgb_u8(r, g, b));
    let base = outline::rounded(&base, outline::BASE_RADIUS * unit);
    let rounded_top = outline::rounded(&top, 4.0 * px);
    let (line, width) = if let Some(mark) = face.ring {
        (mark, 3.0)
    } else {
        (line, width)
    };
    let mut shape = Shape::new();
    if let Some(led) = led {
        for (spread, strength) in [(9.0, 0.1), (5.0, 0.2)] {
            shape = shape.stroke_with(
                base.clone(),
                true,
                spread * px,
                rune::LineCap::Round,
                led.alpha(strength),
            );
        }
    }
    if let Some(mark) = face.ring {
        for (spread, strength) in [(12.0, 0.18), (7.0, 0.35)] {
            shape = shape.stroke_with(
                base.clone(),
                true,
                spread * px,
                rune::LineCap::Round,
                mark.alpha(strength),
            );
        }
    }
    let mut shape = shape
        .fill(base.clone(), base_fill)
        .stroke_with(base, true, width, rune::LineCap::Round, line)
        .fill(rounded_top.clone(), top_fill);
    if let Some(mark) = face.ring {
        shape = shape.stroke_with(rounded_top, true, 1.5, rune::LineCap::Round, mark);
    }
    let key = el().size(w, h).shape(shape);
    let key = legends(key, p, face, &top, legend_angle.to_radians(), px);
    if face.dimmed { key.opacity(0.32) } else { key }
}

fn legends(mut key: El, p: &Palette, face: &Face, top: &[[f32; 2]], rotation: f32, px: f32) -> El {
    let caption = face.legend.caption();
    let label = &face.legend.label;
    if caption.is_empty() && label.is_empty() && face.chord.is_none() {
        return key;
    }
    let (sin, cos) = rotation.sin_cos();
    let [cx, cy] = outline::centre(top);
    let main_size = if face.preview && caption.is_empty() {
        (22. * px).clamp(5., 10.)
    } else {
        (12. * px).max(4.5)
    };
    let ink = LabelInk {
        fill: p.on_dark,
        outline: Some(((main_size * 0.055).max(0.75), p.key_outline)),
    };
    let line = |text: &str, size: f32, above: f32| {
        let (x, y) = (cx + sin * above, cy - cos * above);
        let span = outline::line_width(top, [x, y], rotation, size * 0.5);
        let room = (span - 3. * px).max(1.);
        col()
            .items_center()
            .justify_center()
            .size(room, size * 1.4)
            .absolute(x - room / 2., y - size * 0.7)
            .rotate(rotation)
            .child(legend_line(text, size, room, ink))
    };
    if !label.is_empty() {
        let (scale, lift) = match label.as_str() {
            "." | "," | "'" => (1.2, 0.),
            "`" => (1.45, -0.25),
            ";" => (1.35, 0.14),
            "-" | "=" => (1.35, 0.07),
            "↑" | "↓" | "←" | "→" => (1.18, 0.),
            symbol if symbol.len() == 1 && symbol.as_bytes()[0].is_ascii_punctuation() => {
                (1.18, 0.)
            }
            _ => (1., 0.),
        };
        let size = main_size * scale;
        key = key.child(line(label, size, lift * size));
    }
    if !caption.is_empty() {
        key = key.child(line(caption, (8.5 * px).max(3.5), main_size));
    }
    if let Some(badge) = &face.chord {
        let offset = if label.is_empty() { 0. } else { 15. * px };
        let (x, y) = (cx - sin * offset, cy + cos * offset);
        let height = (14. * px).max(8.).min(18. * px);
        let room = outline::line_width(top, [x, y], rotation, height * 0.5);
        let mut font = TextStyle::new(0.8 * height, 700.);
        let measured = rune::text::measure(&badge.label, &[], font, None).0.max(1.);
        let width = (measured + 8. * px).min(room).max(8. * px);
        font.size *= ((width - 4. * px) / measured).min(1.);
        key = key.child(
            el().size(width, height)
                .absolute(x - width / 2., y - height / 2.)
                .rotate(rotation)
                .center()
                .radius(height / 2.)
                .fill(if badge.editing {
                    p.selection
                } else {
                    p.shadow.alpha(0.72)
                })
                .child(
                    rune::text(badge.label.clone())
                        .font(font)
                        .color(if badge.editing { p.page } else { p.on_dark }),
                ),
        );
    }
    key
}

fn key_button(key: El, face: &Face, index: usize) -> El {
    let key = key
        .hover_brightness(1.2)
        .press_brightness(0.82)
        .press_scale(0.945)
        .key(format!("key/{index}"))
        .role("button")
        .focusable(true);
    match &face.chord {
        Some(badge) => key
            .label(tr!(
                "keyboard.key_index_badge_help",
                index = index,
                badge_help = badge.help
            ))
            .help(badge.help.clone()),
        None => key.label(tr!("keyboard.key_index", index = index)),
    }
}

const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

fn keycap(p: &Palette, key: &keyboards::Key, face: &Face, unit: f32) -> El {
    let boxed = SQUARE.map(|q| [q[0] * key.w, q[1] * key.h]);
    let points = if key.shape.is_empty() {
        &boxed[..]
    } else {
        key.shape
    };
    cap(p, face, points, key.r, key.legend_angle, unit)
}

fn preview_face(kb: &crate::app::Keyboard, index: usize) -> Face {
    Face {
        marked: kb.is_held(index),
        led: kb.active_layer.and_then(|layer| kb.led_color(layer, index)),
        ..Face::default()
    }
}

fn thumbnail_unit(layout: &keyboards::Keyboard, bounds: [f32; 2]) -> f32 {
    (bounds[0] / layout.width).min(bounds[1] / layout.height)
}

pub fn thumbnail(
    p: &Palette,
    layout: &keyboards::Keyboard,
    bounds: [f32; 2],
    source: Option<&crate::app::Keyboard>,
) -> El {
    thumbnail_with(p, layout, bounds, |index| {
        source.map_or_else(Face::default, |kb| preview_face(kb, index))
    })
}

pub fn thumbnail_with(
    p: &Palette,
    layout: &keyboards::Keyboard,
    bounds: [f32; 2],
    face: impl Fn(usize) -> Face,
) -> El {
    let unit = thumbnail_unit(layout, bounds);
    let mut board = el().size(layout.width * unit, layout.height * unit);
    for key in layout.keys {
        board = board.child(
            keycap(p, key, &face(layout.index(key)), unit)
                .absolute(key.x * unit, key.y * unit)
                .rotate(if p.cpu { 0. } else { key.r.to_radians() }),
        );
    }
    board
}

pub fn keyboard(
    p: &Palette,
    layout: &'static keyboards::Keyboard,
    unit: f32,
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let bounds = [0.0, 0.0, layout.width, layout.height];
    board(p, layout, unit, bounds, face, press, false)
}

/// The layout's extent as x, y, width and height in key units, with its drawn LED strips.
pub fn lit_bounds(layout: &keyboards::Keyboard) -> [f32; 4] {
    let mut b = [0.0, 0.0, layout.width, layout.height];
    if !layout.features.lighting {
        return b;
    }
    for [x0, y0, x1, y1] in layout.strips.iter().flat_map(|s| s.segments) {
        b[0] = b[0].min(x0.min(*x1) - 0.1);
        b[1] = b[1].min(y0.min(*y1) - 0.1);
        b[2] = b[2].max(x0.max(*x1) + 0.1);
        b[3] = b[3].max(y0.max(*y1) + 0.1);
    }
    for [x, y] in layout.strips.iter().flat_map(|s| {
        s.outline
            .iter()
            .copied()
            .chain(s.bends.iter().map(|&(_, x, y)| [x, y]))
    }) {
        b[0] = b[0].min(x - 0.16);
        b[1] = b[1].min(y - 0.16);
        b[2] = b[2].max(x + 0.16);
        b[3] = b[3].max(y + 0.16);
    }
    [b[0], b[1], b[2] - b[0], b[3] - b[1]]
}

/// The keyboard with individually selectable strip LEDs.
pub fn lit(
    p: &Palette,
    layout: &'static keyboards::Keyboard,
    unit: f32,
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
    glow: impl Fn(u16) -> Option<Color>,
    paint: impl Fn(&mut State, u16) + Clone + 'static,
) -> El {
    let bounds = lit_bounds(layout);
    let mut drawn = board(p, layout, unit, bounds, face, press, true);
    if !layout.features.lighting {
        return drawn;
    }
    let thick = 0.13 * unit;
    for strip in layout.strips {
        if !strip.outline.is_empty() {
            drawn = drawn.child(super::underglow::ring(
                p.led_hover,
                strip,
                bounds,
                unit,
                |led| glow(led).unwrap_or(p.raised),
                paint.clone(),
            ));
        }
        for (i, [x0, y0, x1, y1]) in strip.segments.iter().enumerate() {
            let led = strip.first + i as u16;
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx.hypot(dy) * unit + thick;
            let color = glow(led);
            let paint = paint.clone();
            drawn = drawn.child(
                el().key(format!("glow/{led}"))
                    .role("button")
                    .label(tr!(
                        "keyboard.strip_name_led_number",
                        strip_name = strip.name,
                        number = i + 1
                    ))
                    .size(length, thick)
                    .radius(thick / 2.0)
                    .fill(color.unwrap_or(p.raised))
                    .border(1.0, color.map_or(p.line, |c| c.mix(p.text, 0.25)))
                    .hover_brightness(1.3)
                    .absolute(
                        ((x0 + x1) / 2.0 - bounds[0]) * unit - length / 2.0,
                        ((y0 + y1) / 2.0 - bounds[1]) * unit - thick / 2.0,
                    )
                    .rotate(dy.atan2(dx))
                    .on_press(move |s: &mut State| paint(s, led)),
            );
        }
    }
    drawn
}

fn board(
    p: &Palette,
    layout: &'static keyboards::Keyboard,
    unit: f32,
    bounds: [f32; 4],
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
    swaps: bool,
) -> El {
    let mut board = el()
        .key("keyboard")
        .size(bounds[2] * unit, bounds[3] * unit)
        .self_center();
    for key in layout.keys {
        let index = layout.index(key);
        let face = face(index);
        let press = press.clone();
        let (x, y) = ((key.x - bounds[0]) * unit, (key.y - bounds[1]) * unit);
        let mut visual = keycap(p, key, &face, unit);
        if p.cpu && key.r != 0. {
            board = board.child(visual.absolute(x, y).inert());
            visual = el().size(key.w * unit, key.h * unit);
        }
        let mut cap = key_button(visual, &face, index)
            .absolute(x, y)
            .rotate(key.r.to_radians())
            .on_press(move |s: &mut State| press(s, index));
        if swaps {
            cap = drag::draggable(cap, index, key, unit);
        }
        board = board.child(cap);
    }
    board
}

/// A plain matrix for keyboards this build has no manifest for.
pub fn grid(
    p: &Palette,
    rows: u8,
    columns: u8,
    unit: f32,
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let mut board = col().key("keyboard").self_center();
    for r in 0..usize::from(rows) {
        let mut line = rune::row();
        for c in 0..usize::from(columns) {
            let index = r * usize::from(columns) + c;
            let press = press.clone();
            let face = face(index);
            line = line.child(
                key_button(cap(p, &face, &SQUARE, 0.0, 0.0, unit), &face, index)
                    .on_press(move |s: &mut State| press(s, index)),
            );
        }
        board = board.child(line);
    }
    board
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corne_matches_the_left_half_of_the_base_drawing() {
        let board = &keyboards::FOOSTAN_CORNE_MINI_36;
        for key in board.keys.iter().filter(|k| k.column < board.columns / 2) {
            let (x, y, angle) = match key.row {
                3 => [(168., 205., 0.), (230., 213., 15.), (295., 224., 30.)]
                    [usize::from(key.column - 3)],
                row => {
                    let col = usize::from(key.column - 1);
                    (
                        28. + 56. * col as f32,
                        [49., 35., 28., 35., 42.][col] + 56. * f32::from(row),
                        0.,
                    )
                }
            };
            assert!(((key.x + key.w / 2.) * 56. - x).abs() < 0.001);
            assert!(((key.y + key.h / 2.) * 56. - y).abs() < 0.001);
            assert_eq!(key.r, angle);
            let other = board
                .keys
                .iter()
                .find(|k| k.row == key.row && k.column == board.columns - 1 - key.column)
                .unwrap();
            assert_eq!((other.y, other.h, other.r), (key.y, key.h, -angle));
        }
    }

    #[test]
    fn mirrored_halves_are_one_key_unit_apart() {
        for board in keyboards::ALL.iter().filter(|b| b.mirrored) {
            let mut left = f32::NEG_INFINITY;
            let mut right = f32::INFINITY;
            for key in board.keys {
                let boxed = SQUARE.map(|[x, y]| [x * key.w, y * key.h]);
                let points = if key.shape.is_empty() {
                    &boxed[..]
                } else {
                    key.shape
                };
                let base = outline::inset(points, outline::GAP / 2.);
                let (sin, cos) = key.r.to_radians().sin_cos();
                for [x, y] in outline::rounded(&base, outline::BASE_RADIUS) {
                    let edge = key.x + key.w / 2. + (x - key.w / 2.) * cos - (y - key.h / 2.) * sin;
                    if key.column < board.columns / 2 {
                        left = left.max(edge);
                    } else {
                        right = right.min(edge);
                    }
                }
            }
            assert!(
                (right - left - 1.).abs() < 0.0001,
                "{} {}",
                board.display_name,
                right - left
            );
        }
    }

    #[test]
    fn defy_thumb_text_follows_each_shape_on_both_hands() {
        let angle = |column| {
            let key = keyboards::DYGMA_DEFY
                .keys
                .iter()
                .find(|k| k.row == 4 && k.column == column)
                .unwrap();
            key.r + key.legend_angle
        };
        for (column, expected) in [0., 3., 19., 41., -33., 34., 5., 0.]
            .into_iter()
            .enumerate()
        {
            assert_eq!(angle(column as u8), expected);
            assert_eq!(angle(15 - column as u8), -expected);
        }
        assert!(
            keyboards::ZSA_VOYAGER_CLASSIC
                .keys
                .iter()
                .all(|key| key.legend_angle == 0.)
        );
    }

    #[test]
    fn super_keycaps_keep_the_side_in_text() {
        use crate::model::keycode::{describe, tap_hold_modifier};
        let key = crate::platform::current().super_key().short;
        for (code, expected) in [
            (tap_hold_modifier(3, 4), key.to_owned()),
            (tap_hold_modifier(7, 4), format!("R {key}")),
            (227, format!("L {key}")),
            (231, format!("R {key}")),
        ] {
            let legend = describe(code);
            let label = if legend.caption().is_empty() {
                &legend.label
            } else {
                legend.caption()
            };
            let line = legend_line(label, 9., 42., Color::WHITE.into());
            assert_eq!(line.text.as_ref().unwrap().content.as_str(), expected);
        }
    }

    #[test]
    fn adding_a_hold_or_switching_to_a_symbol_leaves_the_other_line_in_place() {
        use crate::model::keycode::{describe, tap_hold_modifier};
        let p = crate::ui::theme::Theme::default().palette(true);
        for key in keyboards::DYGMA_DEFY.keys {
            for unit in [22., 66., 130.] {
                let draw = |code| {
                    keycap(
                        &p,
                        key,
                        &Face {
                            legend: describe(code),
                            ..Face::default()
                        },
                        unit,
                    )
                };
                let tap = draw(4);
                let hold = draw(tap_hold_modifier(1, 4));
                assert_eq!(tap.children.len(), 1);
                assert_eq!(hold.children.len(), 2);
                assert_eq!(tap.children[0].style, hold.children[0].style);
                for usage in [44, 45, 47, 51, 52, 54, 55, 56, 79] {
                    let symbol = draw(tap_hold_modifier(1, usage));
                    assert_eq!(hold.children[1].style, symbol.children[1].style);
                    assert_eq!(
                        symbol.children[0].style,
                        draw(usage.into()).children[0].style
                    );
                }
            }
        }
    }

    #[test]
    fn key_labels_have_the_same_white_fill_and_dark_outline_on_every_face() {
        let p = crate::ui::theme::Theme::default().palette(true);
        for led in [None, Some([0, 0, 255]), Some([0, 255, 0]), Some([255; 3])] {
            let face = Face {
                legend: crate::model::keycode::describe(17451),
                led,
                ..Face::default()
            };
            let cap = cap(&p, &face, &SQUARE, 0., 0., 66.);
            assert_eq!(cap.children.len(), 2);
            for line in &cap.children {
                let text = line.children[0].text.as_ref().unwrap();
                assert_eq!(text.color, Color::WHITE);
                assert_eq!(text.cold.text_stroke.unwrap().color, p.key_outline);
            }
        }
    }

    #[test]
    fn preview_highlights_held_keys_and_restores_the_active_layer_colour() {
        let mut s = State::new();
        s.connect_demo();
        s.set_default_layer(2);
        s.show_layer(0);
        s.device_event(config_protocol::Event::Layer(1));
        s.simulate_key(18);
        let kb = s.ready().unwrap();
        assert_eq!(
            (kb.default_layer, s.ui.layer, kb.active_layer),
            (2, 1, Some(1))
        );
        assert!(kb.is_held(18));
        let face = preview_face(kb, 18);
        assert_eq!(face.led, Some([239, 219, 255]));
        assert!(face.marked);
        s.device_event(config_protocol::Event::Layer(0));
        assert!(preview_face(s.ready().unwrap(), 18).marked);
        s.simulate_key(18);
        let released = preview_face(s.ready().unwrap(), 18);
        assert!(!released.marked);
        assert_eq!(released.led, Some([0, 254, 234]));
    }

    #[test]
    fn menu_highlights_only_the_keyboard_reporting_the_press() {
        let mut editor = State::new();
        editor.add_virtual(&keyboards::DYGMA_DEFY);
        editor.add_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
        let corne = editor.id;
        editor.toggle_keyboards();
        for down in [true, false] {
            editor.route(corne, |s| s.simulate_key(10));
            for session in editor.sessions() {
                let kb = session.ready().unwrap();
                let face = preview_face(kb, 10);
                assert_eq!(face.marked, down && session.id == corne);
                assert!(!preview_face(kb, 9).marked);
            }
        }
    }

    #[test]
    fn thumbnails_fit_both_axes() {
        for (width, height) in [(2., 2.), (1., 5.), (16., 5.)] {
            let layout = keyboards::Keyboard {
                width,
                height,
                ..keyboards::BOARD
            };
            let unit = thumbnail_unit(&layout, [148., 72.]);
            assert!(width * unit <= 148. && height * unit <= 72.);
            assert!(width * unit == 148. || height * unit == 72.);
        }
    }

    #[test]
    fn only_interactive_keys_brighten_on_hover() {
        let p = crate::ui::theme::Theme::default().palette(true);
        for layout in keyboards::ALL {
            let preview = thumbnail(&p, layout, [148., 72.], None);
            assert_eq!(preview.children.len(), layout.keys.len());
            assert!(
                preview
                    .children
                    .iter()
                    .all(|key| key.vis.cold.hover_brightness.is_none())
            );
            let editor = keyboard(&p, layout, 32., |_| Face::default(), |_, _| {});
            assert!(
                editor
                    .children
                    .iter()
                    .all(|key| key.vis.cold.hover_brightness.is_some())
            );
        }
    }
}
