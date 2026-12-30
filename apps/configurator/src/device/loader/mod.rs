//! Progress and reconnection for the shared installer.

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

#[cfg(test)]
pub use firmware_installer::dygma::simulate;
