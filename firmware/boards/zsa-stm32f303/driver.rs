#![forbid(unsafe_code)]

pub mod debounce;
pub use keyboard_drivers::{Bus, mcp23018 as expander};
pub mod lighting;
mod platform;
pub mod scan;
pub mod store;
pub mod wiring;

pub use platform::Controller;
pub use usb_composite::{BusPowered, Events, Platform, SessionPower};

pub type Usb<'a, F> = usb_composite::Usb<'a, Controller<F>>;

#[cfg(test)]
pub(crate) mod mock;
