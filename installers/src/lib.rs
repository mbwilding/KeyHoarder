#![forbid(unsafe_code)]

pub mod components;
pub mod dfu;
pub mod dygma;
pub mod paired;
pub mod restore;
pub mod uf2;
pub mod update;
pub mod workflow;

mod package;
#[cfg(target_arch = "wasm32")]
pub use firmware_bundle::web;
pub use firmware_bundle::{Driver, Hosted, Target, desktop_filename, filename, targets};
pub use package::{Package, Payload};
