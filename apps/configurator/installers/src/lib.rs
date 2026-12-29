#![forbid(unsafe_code)]

pub mod dfu;
pub mod dygma;
pub mod restore;
pub mod uf2;

mod package;
#[cfg(target_arch = "wasm32")]
pub use firmware_bundle::web;
pub use firmware_bundle::{Driver, Hosted, Target, Versions, desktop_filename, filename, targets};
pub use package::{Package, Payload};
