#![no_std]
#![forbid(unsafe_code)]

pub use dygma_device::diagnostic_wire;
#[cfg(feature = "spi-diagnostics")]
pub use dygma_split_link::diagnostics;
pub use dygma_split_link::{Matrix, ScanMatrix, battery, controller, half_lighting, wired};
pub mod focus;
pub(crate) use keyboard_engine::roles;
pub use keyboard_engine::{combos, hid, keyboard, layout, lighting, macros};

pub mod delivery {
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub use dygma_split_link::radio_delivery as radio;
    pub use keyboard_engine::delivery::*;
}
