//! One module per page.

pub mod devices;
pub mod firmware;
pub mod layout;
pub mod macros;
pub mod preferences;
pub(crate) mod screens;

use crate::ui::components::controls::Scroll;
use crate::ui::theme::Palette;
use rune::{El, col};

/// The scrolling body under a page header.
pub fn body(p: &Palette, content: El) -> El {
    scrolling(p, "page-body", content).grow(1.)
}

fn scrolling(p: &Palette, key: &str, content: El) -> El {
    col()
        .key(key.to_owned())
        .shrink()
        .min_h(0.0)
        .w_full()
        .child(content)
        .vertical(p)
}
