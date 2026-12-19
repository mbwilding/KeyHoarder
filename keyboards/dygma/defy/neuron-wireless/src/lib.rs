#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(test, all(feature = "n2-reboot", target_arch = "arm")))]
mod bootloader;
#[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
pub mod connection {
    pub use dygma_connection::*;
    pub use usb_composite::rf;
}
#[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
pub mod diagnostics;
#[cfg(all(feature = "first-save", target_arch = "arm"))]
mod first_save;
mod neuron;
pub mod rf_resources;
#[cfg(any(test, target_arch = "arm"))]
#[cfg(feature = "settings-diagnostics")]
mod settings_pages;
pub mod vbus;
pub mod wired;

pub use neuron::Neuron;
#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
pub use usb_composite::FocusReplay;
#[cfg(feature = "hid-tracking")]
pub use usb_composite::HidResume;
pub use usb_composite::{Events, NoPlatform, Platform};

pub type Usb<'a> = usb_composite::Usb<'a, Neuron>;
