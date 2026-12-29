#![no_std]
#![forbid(unsafe_code)]

pub mod is31fl3731;
pub mod ls011b7dh03;
pub mod mcp23018;

/// The I2C bus shared by the right half's expander and the LED drivers. Every transfer is
/// bounded by the implementation and reports failure instead of waiting.
pub trait Bus {
    fn write(&mut self, address: u8, bytes: &[u8]) -> bool;
    fn read(&mut self, address: u8, register: u8, out: &mut [u8]) -> bool;
}
