//! Reusable view parts. Each takes the palette and plain values and returns an element.

pub mod actions;
pub mod battery;
pub mod catalogue;
pub mod controls;
pub(super) mod icons;
pub use icons::Icon;
pub mod keyboard;
pub mod nav;
pub mod notice;
pub mod picker;
pub mod select;
pub mod surface;
mod underglow;

use rune::{Color, El, Shape, TextStyle, el, text};

#[derive(Clone, Copy)]
pub struct LabelInk {
    fill: Color,
    outline: Option<(f32, Color)>,
}

impl From<Color> for LabelInk {
    fn from(fill: Color) -> Self {
        Self {
            fill,
            outline: None,
        }
    }
}

impl LabelInk {
    fn text(self, label: &str, font: TextStyle) -> El {
        let line = text(label.to_owned()).font(font).color(self.fill);
        match self.outline {
            Some((width, color)) => line.text_stroke(width, color),
            None => line,
        }
    }

    fn icon(self, path: &str, [w, h]: [f32; 2], height: f32, stroke: Option<f32>) -> El {
        let mut shape = Shape::new();
        if let Some((width, color)) = self.outline {
            let outer = stroke.unwrap_or_default() + 2. * width;
            shape = shape.stroke_svg(path, outer, rune::LineCap::Round, color);
        }
        let shape = match stroke {
            Some(width) => shape.stroke_svg(path, width, rune::LineCap::Round, self.fill),
            None => shape.fill_svg(path, self.fill),
        };
        el().size(height * w / h, height)
            .shape(shape.view_box(w, h))
    }
}

pub const BLUETOOTH_ICON: &str = "M5 6l14 12-7 4V2l7 4L5 18";

/// A key label with distinct punctuation and arrows at small sizes.
pub fn key_label(label: &str, font: TextStyle, ink: impl Into<LabelInk>) -> El {
    let ink = ink.into();
    let punctuation = |path| ink.icon(path, [24., 24.], font.size, None);
    let path = match label {
        "'" => return punctuation("M10 2H16L13 12H9Z"),
        "," => return punctuation("M12 11C18 11 18 21 8 24L7 21Q11 19 11 18C6 17 7 11 12 11Z"),
        "." => return punctuation("M12 11A4 4 0 1 1 12 19A4 4 0 1 1 12 11Z"),
        "\u{2191}" => "M5 9V1M2 4 5 1 8 4",
        "\u{2193}" => "M5 1v8M2 6 5 9 8 6",
        "\u{2190}" => "M9 5H1M4 2 1 5 4 8",
        "\u{2192}" => "M1 5h8M6 2 9 5 6 8",
        _ => return ink.text(label, font),
    };
    ink.icon(path, [10., 10.], font.size, Some(1.4))
}

/// A modifier named by a legend such as `L Alt`, as its side letter and this system's symbol.
/// `None` when the system writes that modifier as a word.
pub fn modifier(label: &str, font: TextStyle, ink: impl Into<LabelInk>) -> Option<El> {
    let (side, modifier) = crate::platform::Modifier::from_label(label)?;
    let glyph = crate::platform::current().icon(modifier)?;
    let ink = ink.into();
    let mut shown = rune::row().gap(font.size * 0.3).items_center();
    if !side.is_empty() {
        shown = shown.child(ink.text(side, font));
    }
    Some(shown.child(mark(glyph, font.size * 1.3, ink)))
}

/// A platform symbol drawn `height` tall.
pub fn mark(glyph: crate::platform::Glyph, height: f32, ink: impl Into<LabelInk>) -> El {
    ink.into().icon(glyph.path, glyph.size, height, Some(1.6))
}
