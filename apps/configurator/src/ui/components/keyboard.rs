//! The keyboard drawn from its manifest: one keycap per physical key, placed and rotated as the
//! `keyboard.toml` layout says.

use super::outline;
use crate::app::State;
use crate::model::keycode::Legend;
use crate::ui::theme::Palette;
use rune::{Color, El, Shape, TextStyle, col, el, text};

/// Gap between neighbouring keycaps, as a share of a key unit.
const GAP: f32 = 0.136;

#[derive(Default)]
pub struct Face {
    pub legend: Legend,
    pub selected: bool,
    /// A second highlight, such as the members of a combo.
    pub marked: bool,
    /// The color of the key's LED on this layer, when it is lit.
    pub led: Option<[u8; 3]>,
}

/// The largest key unit that fits the layout in `width` by `height`.
pub fn unit(layout: &keyboards::Keyboard, width: f32, height: f32) -> f32 {
    (width / layout.width)
        .min(height / layout.height)
        .clamp(18.0, 64.0)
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
    // A lit key takes its LED's color on its face, as the keyboard shows it. A held or combo
    // key takes the highlight instead, so it stands out on any layer. A selected key keeps its
    // face and gains a ring.
    let led = face.led.filter(|_| !face.marked);
    let (top_fill, base_fill, line, width) = if face.marked {
        (p.accent, p.key_base, p.text, 2.5)
    } else if let Some([r, g, b]) = led {
        let lit = rune::Color::srgb_u8(r, g, b).mix(p.key_base, 0.1);
        let dark = rune::Color::srgb_u8(0, 0, 0);
        (lit, lit.mix(dark, 0.45), lit.mix(dark, 0.25), 1.5)
    } else {
        (p.key, p.key_base, p.key_line, 1.5)
    };
    // Dark legends on light faces.
    let bright = led.is_some_and(|[r, g, b]| {
        0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b) > 125.0
    });
    let (ink, ink_soft) = if bright {
        let dark = rune::Color::srgb_u8(18, 20, 28);
        (dark, dark.alpha(0.7))
    } else if led.is_some() || face.marked {
        (p.text, p.text.alpha(0.8))
    } else {
        (p.text, p.soft)
    };
    let led = led.map(|[r, g, b]| rune::Color::srgb_u8(r, g, b));
    let base = outline::rounded(&base, 5.0 * px);
    let top = outline::rounded(&top, 4.0 * px);
    // A selected key keeps its face and gets a white ring.
    let mark = Color::WHITE;
    let (line, width) = if face.selected {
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
    if face.selected {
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
        .fill(top.clone(), top_fill);
    if face.selected {
        shape = shape.stroke_with(top, true, 1.5, rune::LineCap::Round, mark);
    }
    let main = TextStyle::new((12.0 * px).clamp(4.5, 13.0), 600.0);
    let small = TextStyle::new((9.0 * px).clamp(3.5, 10.0), 600.0);
    let room = (w - left - unit * GAP / 2.0 - 10.0 * px).max(10.0);
    let mut legend = col()
        .items_start()
        .justify_center()
        .w(room)
        .h((h - unit * GAP - 10.0 * px).max(8.0));
    if !face.legend.top.is_empty() {
        legend = legend.child(text(face.legend.top.clone()).font(small).color(ink_soft));
    }
    if !face.legend.label.is_empty() {
        let label = &face.legend.label;
        legend = legend.child(if let Some(shown) = super::modifier(label, main, ink) {
            shown
        } else if label.is_ascii() {
            text(label.clone()).font(main).color(ink).wrap().w_full()
        } else {
            super::key_label(label, main, ink)
        });
    }
    el().size(w, h)
        .shape(shape)
        .hover_brightness(1.2)
        .pl(left + 3.0 * px)
        .pt(unit * GAP / 2.0 + 1.0 * px)
        .child(legend)
}

/// A key being dragged onto another, by matrix position.
struct Dragged(usize);

const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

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
    for [x0, y0, x1, y1] in layout.strips.iter().flat_map(|s| s.segments) {
        b[0] = b[0].min(x0.min(*x1) - 0.1);
        b[1] = b[1].min(y0.min(*y1) - 0.1);
        b[2] = b[2].max(x0.max(*x1) + 0.1);
        b[3] = b[3].max(y0.max(*y1) + 0.1);
    }
    [b[0], b[1], b[2] - b[0], b[3] - b[1]]
}

/// The keyboard with every drawn strip LED as a bar in the color `glow` gives it.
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
    let thick = 0.13 * unit;
    for strip in layout.strips {
        for (i, [x0, y0, x1, y1]) in strip.segments.iter().enumerate() {
            let led = strip.first + i as u16;
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx.hypot(dy) * unit + thick;
            let color = glow(led);
            let paint = paint.clone();
            drawn = drawn.child(
                el().key(format!("glow/{led}"))
                    .role("button")
                    .label(format!("{} LED {}", strip.name, i + 1))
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
        let boxed = SQUARE.map(|q| [q[0] * key.w, q[1] * key.h]);
        let points = if key.shape.is_empty() {
            &boxed[..]
        } else {
            key.shape
        };
        let mut cap = cap(p, &face, points, key.r, unit)
            .key(format!("key/{index}"))
            .role("button")
            .label(format!("Key {index}"))
            .focusable(true)
            .absolute((key.x - bounds[0]) * unit, (key.y - bounds[1]) * unit)
            .rotate(key.r.to_radians())
            .on_press(move |s: &mut State| press(s, index));
        if swaps {
            cap = cap
                .draggable(move |_: &State| Some(rune::DragPayload::new(Dragged(index))))
                .on_payload_drop_as(move |s: &mut State, from: &Dragged, _, _| {
                    s.swap_keys(from.0, index);
                });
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
