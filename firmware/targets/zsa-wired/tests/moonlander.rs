#[path = "../../../boards/zsa-stm32f303/driver.rs"]
mod driver;
pub use driver::*;
use keyboards::{ZSA_MOONLANDER as MODEL, ZSA_MOONLANDER_WIRING as WIRING};
use wiring::*;
const A7_HIGH: bool = true;

#[test]
fn rockets_thumbs_and_flash_reach_their_oryx_positions() {
    let mut input = [0; 12];
    input[5] = 0xf;
    for strobe in 0..4 {
        sense(strobe, 0xfe, &mut input);
    }
    sense(0, 0xdf, &mut input);
    assert_eq!(rows(&input), [0x8000, 0, 0, 0x0240, 0x07e0]);
    assert_eq!(rows(&POPULATED), [0xfe7f, 0xfe7f, 0xfe7f, 0xfe7f, 0xffff]);
}

#[test]
fn paired_keys_use_the_same_channels_on_opposite_drivers() {
    for key in MODEL.keys {
        let mirror = MODEL
            .keys
            .iter()
            .find(|k| k.row == key.row && k.column == MODEL.columns - 1 - key.column)
            .unwrap();
        assert_eq!(
            crate::lighting::channels(key.led.unwrap() as usize),
            crate::lighting::channels(mirror.led.unwrap() as usize)
        );
    }
}
