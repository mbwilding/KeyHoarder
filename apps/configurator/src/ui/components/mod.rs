//! Reusable view parts. Each takes the palette and plain values and returns an element.

pub mod controls;
pub mod keyboard;
pub mod nav;
mod outline;
pub mod picker;
pub mod select;
pub mod surface;

use rune::{Color, El, Shape, TextStyle, el, text};

/// A key label. The four arrows are drawn, because the typeface has no arrow glyphs.
pub fn key_label(label: &str, font: TextStyle, color: Color) -> El {
    let path = match label {
        "\u{2191}" => "M5 9V1M2 4 5 1 8 4",
        "\u{2193}" => "M5 1v8M2 6 5 9 8 6",
        "\u{2190}" => "M9 5H1M4 2 1 5 4 8",
        "\u{2192}" => "M1 5h8M6 2 9 5 6 8",
        _ => return text(label.to_owned()).font(font).color(color),
    };
    let size = font.size;
    el().size(size, size).shape(
        Shape::new()
            .stroke_svg(path, 1.4, rune::LineCap::Round, color)
            .view_box(10.0, 10.0),
    )
}
