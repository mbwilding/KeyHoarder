//! Reusable view parts. Each takes the palette and plain values and returns an element.

pub mod actions;
pub mod controls;
pub mod keyboard;
pub mod nav;
pub mod notice;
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

/// A modifier named by a legend such as `L OS`, as its side letter and this system's symbol.
/// `None` when the system writes that modifier as a word.
pub fn modifier(label: &str, font: rune::TextStyle, color: Color) -> Option<El> {
    let (side, modifier) = crate::platform::Modifier::from_label(label)?;
    let glyph = crate::platform::current().icon(modifier)?;
    let mut shown = rune::row().gap(font.size * 0.3).items_center();
    // The side is written as the legend wrote it: `L` on a keycap, `Left` on a chip.
    let side = label.split_once(' ').map_or(side, |(word, _)| word);
    if !side.is_empty() {
        shown = shown.child(rune::text(side.to_owned()).font(font).color(color));
    }
    Some(shown.child(mark(glyph, font.size * 1.3, color)))
}

/// A platform mark, such as the OS key's logo, drawn `height` tall.
pub fn mark(glyph: crate::platform::Glyph, height: f32, color: Color) -> El {
    let [w, h] = glyph.size;
    let shape = if glyph.filled {
        Shape::new().fill_svg(glyph.path, color)
    } else {
        Shape::new().stroke_svg(glyph.path, 1.6, rune::LineCap::Round, color)
    };
    el().size(height * w / h, height)
        .shape(shape.view_box(w, h))
}
