#![no_std]
#![forbid(unsafe_code)]

use dygma_protocol::{ROWS, Side};

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Matrix {
    left: [u8; ROWS],
    right: [u8; ROWS],
}

impl Matrix {
    pub fn update(&mut self, side: Side, rows: [u8; ROWS]) {
        match side {
            Side::Left => self.left = rows,
            Side::Right => self.right = rows,
        }
    }

    pub fn release(&mut self, side: Side) {
        self.update(side, [0; ROWS]);
    }

    pub fn rows(&self) -> [u16; ROWS] {
        core::array::from_fn(|i| u16::from_le_bytes([self.left[i], self.right[i].reverse_bits()]))
    }
}

pub mod battery;
pub mod combos;
pub mod controller;
pub mod delivery;
pub use dygma_device::diagnostic_wire;
#[cfg(feature = "spi-diagnostics")]
pub mod diagnostics;
pub mod focus;
pub use hid_reports as hid;
pub mod keyboard;
pub mod layout;
pub mod lighting;
pub mod macros;
mod pointer;
mod roles;
mod shift;
pub mod wired;
