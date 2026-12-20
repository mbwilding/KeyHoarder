#![no_std]
#![forbid(unsafe_code)]

pub mod debounce;
use core::marker::PhantomData;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Left,
    Right,
}

/// Places one row of each half into a row of the logical matrix.
pub trait Columns {
    fn join(left: u8, right: u8) -> u16;
}

/// Left columns in the low byte, right columns mirrored into the high byte.
pub struct MirroredRight;

impl Columns for MirroredRight {
    fn join(left: u8, right: u8) -> u16 {
        u16::from_le_bytes([left, right.reverse_bits()])
    }
}

/// Row bitmaps from two halves joined into one matrix. A disconnected half reads as released.
pub struct Split<const ROWS: usize, C> {
    left: [u8; ROWS],
    right: [u8; ROWS],
    columns: PhantomData<C>,
}

impl<const ROWS: usize, C> Default for Split<ROWS, C> {
    fn default() -> Self {
        Self {
            left: [0; ROWS],
            right: [0; ROWS],
            columns: PhantomData,
        }
    }
}

impl<const ROWS: usize, C> core::fmt::Debug for Split<ROWS, C> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Split")
            .field("left", &self.left)
            .field("right", &self.right)
            .finish()
    }
}

impl<const ROWS: usize, C> PartialEq for Split<ROWS, C> {
    fn eq(&self, other: &Self) -> bool {
        self.left == other.left && self.right == other.right
    }
}

impl<const ROWS: usize, C> Eq for Split<ROWS, C> {}

impl<const ROWS: usize, C: Columns> Split<ROWS, C> {
    pub fn update(&mut self, half: Half, rows: [u8; ROWS]) {
        match half {
            Half::Left => self.left = rows,
            Half::Right => self.right = rows,
        }
    }

    pub fn half(&self, half: Half) -> [u8; ROWS] {
        match half {
            Half::Left => self.left,
            Half::Right => self.right,
        }
    }

    pub fn release(&mut self, half: Half) {
        self.update(half, [0; ROWS]);
    }

    pub fn rows(&self) -> [u16; ROWS] {
        core::array::from_fn(|i| C::join(self.left[i], self.right[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_right_half_fills_the_high_byte_from_the_outer_edge() {
        let mut split = Split::<2, MirroredRight>::default();
        split.update(Half::Left, [0b0000_0001, 0]);
        split.update(Half::Right, [0b0000_0001, 0b1000_0000]);
        assert_eq!(split.rows(), [0x8001, 0x0100]);
        split.release(Half::Right);
        assert_eq!(split.rows(), [0x0001, 0]);
    }
}
