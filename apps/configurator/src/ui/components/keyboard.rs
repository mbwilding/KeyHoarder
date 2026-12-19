//! The keyboard drawn from its manifest: one keycap per physical key, placed and rotated as the
//! `keyboard.toml` layout says.

use crate::app::State;
use crate::model::keycode::Legend;
use crate::ui::theme::{self, Palette};
use rune::{El, TextStyle, col, el, text};

/// Gap between neighbouring keycaps, as a share of a key unit.
const GAP: f32 = 0.12;

#[derive(Default)]
pub struct Face {
    pub legend: Legend,
    pub selected: bool,
    /// A second highlight, such as the members of a combo.
    pub marked: bool,
}

/// The largest key unit that fits the layout in `width` by `height`.
pub fn unit(layout: &keyboards::Keyboard, width: f32, height: f32) -> f32 {
    (width / layout.width)
        .min(height / layout.height)
        .clamp(26.0, 64.0)
}

fn cap(p: &Palette, face: &Face, w: f32, h: f32, unit: f32) -> El {
    let long = face.legend.label.chars().count() as f32 * 0.15 * unit > w - 6.0;
    let scale = if long { 0.18 } else { 0.24 };
    let main = TextStyle::new((unit * scale).clamp(7.0, 14.0), 600.0);
    let small = TextStyle::new((unit * 0.16).clamp(6.0, 10.0), 600.0);
    let (fill, line, width) = if face.selected {
        (p.accent, p.text, 2.0)
    } else if face.marked {
        (p.accent.alpha(0.45), p.accent_soft, 1.5)
    } else {
        (p.key, p.key_line, 1.0)
    };
    let mut legend = col().items_center().gap(1.0);
    if !face.legend.top.is_empty() {
        legend = legend.child(
            text(face.legend.top.clone())
                .font(small)
                .color(if face.selected { p.text } else { p.muted }),
        );
    }
    if !face.legend.label.is_empty() {
        legend = legend.child(text(face.legend.label.clone()).font(main).color(p.text));
    }
    el().size(w, h)
        .radius(theme::RADIUS)
        .fill(fill)
        .border(width, line)
        .hover_fill(if face.selected { p.accent } else { p.key_hover })
        .center()
        .child(legend)
}

pub fn keyboard(
    p: &Palette,
    layout: &'static keyboards::Keyboard,
    unit: f32,
    face: impl Fn(usize) -> Face,
    press: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let gap = unit * GAP;
    let mut board = el()
        .key("keyboard")
        .size(layout.width * unit, layout.height * unit)
        .self_center();
    for key in layout.keys {
        let index = layout.index(key);
        let (w, h) = (key.w * unit - gap, key.h * unit - gap);
        let face = face(index);
        let press = press.clone();
        board = board.child(
            cap(p, &face, w, h, unit)
                .key(format!("key/{index}"))
                .role("button")
                .label(format!("Key {index}"))
                .focusable(true)
                .absolute(key.x * unit + gap / 2.0, key.y * unit + gap / 2.0)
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
    let mut board = col().key("keyboard").gap(4.0).self_center();
    for r in 0..usize::from(rows) {
        let mut line = rune::row().gap(4.0);
        for c in 0..usize::from(columns) {
            let index = r * usize::from(columns) + c;
            let press = press.clone();
            line = line.child(
                cap(p, &face(index), unit, unit * 0.8, unit)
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
