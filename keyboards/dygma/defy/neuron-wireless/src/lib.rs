#![no_std]
#![forbid(unsafe_code)]

pub mod bridge;
#[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
pub mod connection {
    pub use dygma_connection::*;
    pub use usb_composite::rf;
}
#[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
pub mod diagnostics;
#[cfg(any(test, all(feature = "n2-reboot", target_arch = "arm")))]
mod n2;
mod neuron;
#[cfg(any(test, target_arch = "arm"))]
mod nvmc;
pub mod rf_resources;
pub mod vbus;

pub use neuron::Neuron;
#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
pub use usb_composite::FocusReplay;
#[cfg(feature = "hid-tracking")]
pub use usb_composite::HidResume;
pub use usb_composite::{Events, NoPlatform, Platform};

pub type Usb<'a> = usb_composite::Usb<'a, Neuron>;
