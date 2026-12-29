#![no_std]
#![forbid(unsafe_code)]
#![cfg(target_os = "none")]

use embassy_stm32::{
    Config,
    i2c::{I2c, Master},
    mode::Blocking,
    rcc,
    time::Hertz,
    uid,
};
use keyboard_drivers::Bus;

pub const CORE_HZ: u32 = 72_000_000;

pub fn init_hse_8mhz() -> embassy_stm32::Peripherals {
    let mut config = Config::default();
    config.rcc.hse = Some(rcc::Hse {
        freq: Hertz::mhz(8),
        mode: rcc::HseMode::Oscillator,
    });
    config.rcc.pll = Some(rcc::Pll {
        src: rcc::PllSource::HSE,
        prediv: rcc::PllPreDiv::DIV1,
        mul: rcc::PllMul::MUL9,
    });
    config.rcc.sys = rcc::Sysclk::PLL1_P;
    config.rcc.ahb_pre = rcc::AHBPrescaler::DIV1;
    config.rcc.apb1_pre = rcc::APBPrescaler::DIV2;
    config.rcc.apb2_pre = rcc::APBPrescaler::DIV2;
    embassy_stm32::init(config)
}

pub fn device_id() -> [u32; 2] {
    let id = uid::uid();
    let word = |at: usize| u32::from_le_bytes([id[at], id[at + 1], id[at + 2], id[at + 3]]);
    [word(0) ^ word(8), word(4)]
}

pub struct Wire(pub I2c<'static, Blocking, Master>);

impl Bus for Wire {
    fn write(&mut self, address: u8, bytes: &[u8]) -> bool {
        self.0.blocking_write(address, bytes).is_ok()
    }

    fn read(&mut self, address: u8, register: u8, out: &mut [u8]) -> bool {
        self.0
            .blocking_write_read(address, &[register], out)
            .is_ok()
    }
}
