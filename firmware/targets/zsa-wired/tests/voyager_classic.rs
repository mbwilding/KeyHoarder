#[path = "../../../boards/zsa-stm32f303/driver.rs"]
mod driver;
pub use driver::*;
use keyboards::{ZSA_VOYAGER_CLASSIC as MODEL, ZSA_VOYAGER_CLASSIC_WIRING as WIRING};
use wiring::*;
const A7_HIGH: bool = false;

#[test]
fn the_thumb_keys_sit_on_the_last_row() {
    assert_eq!(
        [logical(24), logical(25), logical(50), logical(51)],
        [(4, 4), (4, 5), (4, 6), (4, 7)]
    );
    assert_eq!([logical(0), logical(23)], [(0, 0), (3, 5)]);
    assert_eq!([logical(26), logical(49)], [(0, 6), (3, 11)]);
}

#[test]
fn switches_without_a_key_are_dropped() {
    let mut electrical = [0x7f; ELECTRICAL_ROWS];
    assert!(!plausible(&electrical));
    assert_eq!(rows(&electrical), [0xfff, 0xfff, 0xfff, 0xfff, 0x0f0]);
    electrical[HALF_ROWS..].copy_from_slice(&POPULATED[HALF_ROWS..]);
    assert!(plausible(&electrical));
}

#[test]
fn the_expander_lines_run_against_the_matrix() {
    assert_eq!(POPULATED[HALF_ROWS..], [0x3f, 0x3f, 0x3f, 0x3e, 0x04, 0x60]);
    let mut electrical = [0u8; ELECTRICAL_ROWS];
    sense(0, 0b1111_1110, &mut electrical);
    assert_eq!(electrical[11], 1 << 6);
    sense(6, 0b1101_1111, &mut electrical);
    assert_eq!(electrical[6], 1);
    sense(4, 0xff, &mut electrical);
    assert_eq!(
        electrical.iter().map(|row| row.count_ones()).sum::<u32>(),
        2
    );
}
#[test]
fn channel_offsets_match_the_voyager_wiring() {
    let expected = [
        [17, 1, 50],
        [18, 2, 34],
        [19, 3, 35],
        [20, 4, 36],
        [21, 5, 37],
        [22, 6, 38],
        [23, 7, 39],
        [112, 96, 128],
        [113, 97, 129],
        [114, 98, 130],
        [115, 99, 131],
        [116, 100, 132],
        [117, 101, 133],
        [25, 9, 58],
        [26, 10, 42],
        [27, 11, 43],
        [28, 12, 44],
        [29, 13, 45],
        [30, 14, 46],
        [31, 15, 47],
        [120, 104, 136],
        [121, 105, 137],
        [122, 106, 138],
        [123, 107, 139],
        [124, 108, 140],
        [125, 109, 141],
        [22, 6, 38],
        [21, 5, 37],
        [20, 4, 36],
        [19, 3, 35],
        [18, 2, 34],
        [17, 1, 50],
        [116, 100, 132],
        [115, 99, 131],
        [114, 98, 130],
        [113, 97, 129],
        [112, 96, 128],
        [23, 7, 39],
        [29, 13, 45],
        [28, 12, 44],
        [27, 11, 43],
        [26, 10, 42],
        [25, 9, 58],
        [117, 101, 133],
        [123, 107, 139],
        [122, 106, 138],
        [121, 105, 137],
        [120, 104, 136],
        [31, 15, 47],
        [30, 14, 46],
        [125, 109, 141],
        [124, 108, 140],
    ];
    assert_eq!(
        core::array::from_fn::<_, KEYS, _>(lighting::channels),
        expected
    );
}
