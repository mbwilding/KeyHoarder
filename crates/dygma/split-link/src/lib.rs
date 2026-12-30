#![no_std]
#![forbid(unsafe_code)]

use dygma_protocol::{ROWS, Side};
#[cfg(defy_matrix)]
use keyboard_engine::keyboard::{Keyboard, Output};
mod delivery;
use split_matrix::{Half, MirroredRight, Split};

pub mod battery;
pub mod controller;
#[cfg(feature = "spi-diagnostics")]
pub mod diagnostics;
pub mod half_lighting;
#[cfg(feature = "maintenance")]
pub mod maintenance;
#[cfg(any(feature = "host-model", feature = "rf-replay"))]
pub mod radio_delivery;
pub mod wired;

#[cfg(defy_matrix)]
const _: () = assert!(ROWS == keyboard_engine::geometry::ROWS);

/// Both Defy halves. The right half scans its columns from the outer edge.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Matrix(Split<ROWS, MirroredRight>);

fn half(side: Side) -> Half {
    match side {
        Side::Left => Half::Left,
        Side::Right => Half::Right,
    }
}

impl Matrix {
    pub fn update(&mut self, side: Side, rows: [u8; ROWS]) {
        self.0.update(half(side), rows);
    }

    pub fn release(&mut self, side: Side) {
        self.0.release(half(side));
    }

    pub fn half(&self, side: Side) -> [u8; ROWS] {
        self.0.half(half(side))
    }

    pub fn rows(&self) -> [u16; ROWS] {
        self.0.rows()
    }
}

/// Scans the joined halves of a split [`Matrix`].
#[cfg(defy_matrix)]
pub trait ScanMatrix {
    fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(Output));
}

#[cfg(defy_matrix)]
impl ScanMatrix for Keyboard {
    fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(Output)) {
        self.scan_rows(matrix.rows(), || {}, emit);
    }
}

#[cfg(all(
    feature = "rf-replay",
    any(not(target_os = "none"), feature = "dock-replay")
))]
pub mod dock;
