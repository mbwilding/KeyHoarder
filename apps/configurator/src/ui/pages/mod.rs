//! One module per page.

pub mod combos;
pub mod devices;
pub mod firmware;
pub mod layout;
pub mod live;
pub mod macros;
pub mod preferences;
pub mod superkeys;

use crate::ui::theme::Palette;
use rune::{El, ScrollSpec, col};

/// The scrolling body under a page header.
pub fn body(_p: &Palette, content: El) -> El {
    col()
        .key("page-body")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .child(content)
}
