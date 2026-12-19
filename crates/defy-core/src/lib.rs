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
pub mod controller;
pub use dygma_device::diagnostic_wire;
#[cfg(feature = "spi-diagnostics")]
pub mod diagnostics;
pub mod focus;
pub mod half_lighting;
pub(crate) use keyboard_engine::roles;
pub use keyboard_engine::{combos, hid, keyboard, layout, lighting, macros};
pub mod wired;

pub mod delivery {
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub use crate::radio_delivery as radio;
    pub use keyboard_engine::delivery::*;
}
#[cfg(any(feature = "host-model", feature = "rf-replay"))]
pub mod radio_delivery;

const _: () = assert!(dygma_protocol::ROWS == keyboard_engine::geometry::ROWS);

/// Scans the joined halves of a split [`Matrix`].
pub trait ScanMatrix {
    fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(keyboard::Output));
}

impl ScanMatrix for keyboard::Keyboard {
    fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(keyboard::Output)) {
        self.scan_rows(matrix.rows(), || {}, emit);
    }
}
