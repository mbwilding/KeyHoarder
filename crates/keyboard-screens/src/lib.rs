#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "render")]
mod canvas;
#[cfg(feature = "render")]
mod render;
#[cfg(feature = "render")]
pub use canvas::Canvas;
#[cfg(feature = "render")]
pub use render::*;

mod layout;
mod media;

pub use hardware_profiles::DisplayMode;
pub use layout::*;
pub use media::*;
