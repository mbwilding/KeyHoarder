use dygma_device::defy::memory::{BONDS, PAGE};
#[cfg(any(test, feature = "radio-guest"))]
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};

pub use keyboard_bluetooth::bonds::{COUNT, Error, MAX_PEER};
pub type Bonds = keyboard_bluetooth::bonds::Bonds<{ BONDS.start }, PAGE>;

const _: () = assert!(Bonds::END == BONDS.end);

#[cfg(any(test, feature = "radio-guest"))]
pub mod simulated;

#[cfg(test)]
mod tests;
