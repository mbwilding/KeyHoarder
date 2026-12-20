//! The keyboard drawn from its manifest: one keycap per physical key, placed and rotated as the
//! `keyboard.toml` layout says.

use super::outline;
use crate::app::State;
use crate::model::keycode::Legend;
use crate::ui::theme::Palette;
use rune::{El, Shape, TextStyle, col, el, text};

/// Gap between neighbouring keycaps, as a share of a key unit.
const GAP: f32 = 0.136;

#[derive(Default)]
pub struct Face {
    pub legend: Legend,
    pub selected: bool,
    /// A second highlight, such as the members of a combo.
    pub marked: bool,
    /// The colour of the key's LED on this layer, when it is lit.
    pub led: Option<[u8; 3]>,
}

/// The largest key unit that fits the layout in `width` by `height`.
pub fn unit(layout: &keyboards::Keyboard, width: f32, height: f32) -> f32 {
    (width / layout.width)
        .min(height / layout.height)
        .clamp(26.0, 64.0)
}

/// A keycap drawn from its outline: a base with a raised face and the legend at the top left.
fn cap(p: &Palette, face: &Face, outline_pts: &[[f32; 2]], turn: f32, unit: f32) -> El {
    let px = unit / 66.0;
    let (w, h) = outline_pts.iter().fold((0.0f32, 0.0f32), |(w, h), q| {
        (w.max(q[0] * unit), h.max(q[1] * unit))
    });
    let scaled: Vec<[f32; 2]> = outline_pts
        .iter()
        .map(|q| [q[0] * unit, q[1] * unit])
        .collect();
    let base = outline::inset(&scaled, unit * GAP / 2.0);
    let (sin, cos) = turn.to_radians().sin_cos();
    let lift = [-sin * 4.0 * px, -cos * 4.0 * px];
    let top: Vec<[f32; 2]> = outline::inset(&base, 4.0 * px)
        .iter()
        .map(|q| [q[0] + lift[0], q[1] + lift[1]])
        .collect();
    let left = outline::left_at(&top, h / 2.0 - 4.0 * px);
    let left = if left.is_finite() { left } else { 0.0 };
    let (top_fill, base_fill, line, width) = if face.selected {
        (p.accent, p.accent.alpha(0.55), p.text, 2.0)
    } else if face.marked {
        (p.accent.alpha(0.5), p.key_base, p.accent_soft, 1.5)
    } else {
        (p.key, p.key_base, p.key_line, 1.5)
    };
    let led = face
        .led
        .filter(|_| !face.selected)
        .map(|[r, g, b]| rune::Color::srgb_u8(r, g, b));
    let (top_fill, base_fill, line) = match led {
        Some(led) => (top_fill.mix(led, 0.18), base_fill.mix(led, 0.4), led),
        None => (top_fill, base_fill, line),
    };
    let base = outline::rounded(&base, 5.0 * px);
    let top = outline::rounded(&top, 4.0 * px);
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
    let mut shape = shape
        .fill(base.clone(), base_fill)
        .stroke_with(base, true, width, rune::LineCap::Round, line)
        .fill(top.clone(), top_fill);
    if face.selected {
        shape = shape.stroke_with(top, true, 1.5, rune::LineCap::Round, p.text);
    }
    let main = TextStyle::new((12.0 * px).clamp(8.0, 13.0), 600.0);
    let small = TextStyle::new((9.0 * px).clamp(6.5, 10.0), 600.0);
    let room = (w - left - unit * GAP / 2.0 - 10.0 * px).max(10.0);
    let mut legend = col()
        .items_start()
        .justify_center()
        .w(room)
        .h((h - unit * GAP - 10.0 * px).max(8.0));
    if !face.legend.top.is_empty() {
        legend = legend.child(
            text(face.legend.top.clone())
                .font(small)
                .color(if face.selected { p.text } else { p.soft }),
        );
    }
    if !face.legend.label.is_empty() {
        let label = &face.legend.label;
        let side = match label.as_str() {
            "L OS" => Some("L"),
            "R OS" => Some("R"),
            _ => None,
        };
        legend = legend.child(if let Some(side) = side {
            rune::row()
                .gap(4.0 * px)
                .items_center()
                .child(text(side).font(main).color(p.text))
                .child(super::mark(
                    crate::platform::current().super_icon(),
                    main.size * 1.3,
                    p.text,
                ))
        } else if label.is_ascii() {
            text(label.clone()).font(main).color(p.text).wrap().w_full()
        } else {
            super::key_label(label, main, p.text)
        });
    }
    el().size(w, h)
        .shape(shape)
        .hover_brightness(1.2)
        .pl(left + 3.0 * px)
        .pt(unit * GAP / 2.0 + 1.0 * px)
        .child(legend)
}

const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

pub fn keyboard(
    p: &Palette,
    layout: &'static keyboards::Keyboard,
    unit: f32,
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let mut board = el()
        .key("keyboard")
        .size(layout.width * unit, layout.height * unit)
        .self_center();
    for key in layout.keys {
        let index = layout.index(key);
        let face = face(index);
        let press = press.clone();
        let boxed = SQUARE.map(|q| [q[0] * key.w, q[1] * key.h]);
        let points = if key.shape.is_empty() {
            &boxed[..]
        } else {
            key.shape
        };
        board = board.child(
            cap(p, &face, points, key.r, unit)
                .key(format!("key/{index}"))
                .role("button")
                .label(format!("Key {index}"))
                .focusable(true)
                .absolute(key.x * unit, key.y * unit)
                .rotate(key.r.to_radians())
                .on_press(move |s: &mut State| press(s, index)),
        );
    }
    board
}

/// A plain matrix for keyboards this build has no manifest for.
pub fn grid(
    p: &Palette,
    rows: u8,
    columns: u8,
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let unit = 50.0;
    let mut board = col().key("keyboard").self_center();
    for r in 0..usize::from(rows) {
        let mut line = rune::row();
        for c in 0..usize::from(columns) {
            let index = r * usize::from(columns) + c;
            let press = press.clone();
            line = line.child(
                cap(p, &face(index), &SQUARE, 0.0, unit)
                    .key(format!("key/{index}"))
                    .role("button")
                    .label(format!("Key {index}"))
                    .focusable(true)
                    .on_press(move |s: &mut State| press(s, index)),
            );
        }
        board = board.child(line);
    }
    board
}
