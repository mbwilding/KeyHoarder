#![no_std]

#[cfg(all(target_os = "none", feature = "embassy"))]
pub mod spi;

pub const SIO: usize = 0xd0000000;
pub const IO: usize = 0x40014000;
pub const PADS: usize = 0x4001c000;
pub const TIMER: usize = 0x40054028;
pub const RESET: usize = 0x4000c000;
pub const SPI: usize = 0x4003c000;
pub const STATUS: usize = SPI + 12;
pub const DATA: usize = SPI + 8;

#[cfg(all(target_os = "none", feature = "embassy"))]
pub fn flash<const SIZE: usize>(
    peripheral: embassy_rp::Peri<'static, embassy_rp::peripherals::FLASH>,
) -> (
    embassy_rp::flash::Flash<
        'static,
        embassy_rp::peripherals::FLASH,
        embassy_rp::flash::Blocking,
        SIZE,
    >,
    [u32; 2],
) {
    let mut flash = embassy_rp::flash::Flash::new_blocking(peripheral);
    let mut id = [0; 8];
    flash.blocking_unique_id(&mut id).unwrap();
    (
        flash,
        [
            u32::from_le_bytes(id[..4].try_into().unwrap()),
            u32::from_le_bytes(id[4..].try_into().unwrap()),
        ],
    )
}
