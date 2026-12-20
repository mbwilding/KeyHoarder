//! One module per page.

pub mod devices;
pub mod firmware;
pub mod layout;
pub mod macros;
pub mod preferences;

use crate::ui::theme::Palette;
use rune::{El, ScrollSpec, col};

/// The scrolling body under a page header.
pub fn body(_p: &Palette, content: El) -> El {
    scrolling(content).grow(1.)
}

fn scrolling(content: El) -> El {
    col()
        .key("page-body")
        .shrink()
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .child(content)
}
