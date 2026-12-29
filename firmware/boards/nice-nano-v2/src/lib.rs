#![no_std]
#![deny(unsafe_code)]

#[cfg(target_os = "none")]
pub mod device;
pub use hardware_profiles::nice_nano::*;

pub fn millivolts(raw: i16) -> u16 {
    // 12 bit SAADC, 0.6 V reference, 1/6 gain and VDDH divided by five.
    let mv = ((u32::from(raw.max(0) as u16) * 18000 + 2048) / 4096) as u16;
    if (2500..=4350).contains(&mv) { mv } else { 0 }
}

#[test]
fn voltage_conversion() {
    assert_eq!(millivolts(910), 3999);
    for raw in [-1, 0, 4095] {
        assert_eq!(millivolts(raw), 0);
    }
}
