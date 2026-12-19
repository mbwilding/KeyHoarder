#![no_std]
#![forbid(unsafe_code)]

use dygma_protocol::{ROWS, Side};
use keyboard_engine::keyboard::{Keyboard, Output};
use keyboard_engine::{delivery, lighting};

pub mod battery;
pub mod controller;
#[cfg(feature = "spi-diagnostics")]
pub mod diagnostics;
pub mod half_lighting;
#[cfg(any(feature = "host-model", feature = "rf-replay"))]
pub mod radio_delivery;
pub mod wired;

const _: () = assert!(ROWS == keyboard_engine::geometry::ROWS);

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

/// Scans the joined halves of a split [`Matrix`].
pub trait ScanMatrix {
    fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(Output));
}

impl ScanMatrix for Keyboard {
    fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(Output)) {
        self.scan_rows(matrix.rows(), || {}, emit);
    }
}
