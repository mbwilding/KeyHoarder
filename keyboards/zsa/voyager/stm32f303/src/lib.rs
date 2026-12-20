#![no_std]
#![forbid(unsafe_code)]

pub mod debounce;
pub mod expander;
pub mod lighting;
pub mod scan;
mod voyager;
pub mod wiring;

pub use usb_composite::{Events, Platform, SessionPower};
pub use voyager::{BusPowered, Voyager};

pub type Usb<'a> = usb_composite::Usb<'a, Voyager>;

/// The I2C bus shared by the right half's expander and the LED drivers. Every transfer is
/// bounded by the implementation and reports failure instead of waiting.
pub trait Bus {
    fn write(&mut self, address: u8, bytes: &[u8]) -> bool;
    fn read(&mut self, address: u8, register: u8, out: &mut [u8]) -> bool;
}

#[cfg(test)]
pub(crate) mod mock;
