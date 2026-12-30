#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "ble-replay")]
pub use usb_composite::bluetooth;
#[cfg(feature = "ble-replay")]
pub mod ble_host;
#[cfg(all(feature = "ble-config", feature = "first-save"))]
pub mod bluetooth_settings;
pub mod bridge;
#[cfg(feature = "half-capture")]
pub mod capture;
#[cfg(feature = "half-recovery")]
pub mod recovery;
#[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
pub mod rf;
#[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
pub mod connection {
    pub use crate::rf;
    pub use dygma_connection::*;
    #[cfg(feature = "rf-replay")]
    pub use dygma_rf_gateway as gateway;
}
#[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
pub mod diagnostics;
#[cfg(any(test, all(feature = "n2-reboot", target_arch = "arm")))]
mod n2;
mod neuron;
#[cfg(any(test, target_arch = "arm"))]
mod nvmc;
#[cfg(all(feature = "first-save", feature = "radio-trial", target_arch = "arm"))]
pub use nvmc::store::BondFlash;
#[cfg(all(feature = "first-save", feature = "radio-trial", target_arch = "arm"))]
pub type PeerPages<'a, 'd> = nvmc::store::Region<'a, 'd, true>;
#[cfg(all(feature = "rf-replay", target_os = "none"))]
pub mod rf_host;
pub mod rf_resources;
#[cfg(feature = "radio-trial")]
pub mod rf_session;
#[cfg(any(feature = "first-save", not(target_os = "none")))]
pub mod save_timing;
pub mod status_light;
pub mod vbus;

pub use neuron::Neuron;
#[cfg(feature = "hid-tracking")]
pub use usb_composite::HidResume;
pub use usb_composite::{Events, NoPlatform, Platform};

pub type Usb<'a> = usb_composite::Usb<'a, Neuron<'a>>;
