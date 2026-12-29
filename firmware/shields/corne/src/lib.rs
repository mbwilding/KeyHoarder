#![no_std]
#![forbid(unsafe_code)]

use hardware_profiles::MatrixPins;
pub mod controls;
use split_matrix::Columns;

pub struct Corne<const N: usize>;

impl<const N: usize> Columns for Corne<N> {
    fn join(left: u8, right: u8) -> u16 {
        const { assert!(N == 5 || N == 6) };
        let offset = 6 - N;
        let mask = (1 << N) - 1;
        (u16::from(left & mask) << offset)
            | (u16::from((right & mask).reverse_bits()) << (4 - offset))
    }
}

pub const fn thumb_mask(columns: usize) -> u8 {
    0b111 << (columns - 3)
}

#[test]
fn mini_and_full_width_share_the_inner_columns() {
    assert_eq!(Corne::<5>::join(31, 31), 0x7fe);
    assert_eq!(Corne::<6>::join(63, 63), 0xfff);
    for bit in 0..5 {
        let key = 1 << bit;
        assert_eq!(
            Corne::<5>::join(key, key),
            Corne::<6>::join(key << 1, key << 1)
        );
    }
}

pub fn six_columns<P>(p: MatrixPins<P>) -> ([P; 4], [P; 6]) {
    (
        [p.d4, p.d5, p.d6, p.d7],
        [p.d21, p.d20, p.d19, p.d18, p.d15, p.d14],
    )
}

pub fn five_columns<P>(p: MatrixPins<P>) -> ([P; 4], [P; 5]) {
    let (rows, [_, a, b, c, d, e]) = six_columns(p);
    (rows, [a, b, c, d, e])
}

#[test]
fn connector_wiring_keeps_the_display_free() {
    let pins = || MatrixPins {
        d4: 4,
        d5: 5,
        d6: 6,
        d7: 7,
        d14: 14,
        d15: 15,
        d18: 18,
        d19: 19,
        d20: 20,
        d21: 21,
    };
    let (rows, cols) = six_columns(pins());
    assert_eq!(rows, [4, 5, 6, 7]);
    assert_eq!(cols, [21, 20, 19, 18, 15, 14]);
    assert_eq!(five_columns(pins()).1, cols[1..]);
    for pin in [1, 2, 3] {
        assert!(!rows.contains(&pin) && !cols.contains(&pin));
    }
}
