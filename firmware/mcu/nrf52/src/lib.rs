#![no_std]
#![cfg(target_os = "none")]

use embassy_nrf::{
    config::{Config, Debug, HfclkSource},
    interrupt::Priority,
    pac,
};

use cortex_m::{interrupt, register::primask};
#[cfg(feature = "softdevice")]
use {
    core::sync::atomic::{AtomicBool, Ordering},
    cortex_m::register::{basepri, basepri_max},
};

pub fn device_id() -> [u32; 2] {
    [pac::FICR.deviceid(0).read(), pac::FICR.deviceid(1).read()]
}

pub fn usb_powered() -> bool {
    pac::POWER.usbregstatus().read().vbusdetect()
}

pub fn config() -> Config {
    let mut config = Config::default();
    config.debug = Debug::NotConfigured;
    config.hfclk_source = HfclkSource::ExternalXtal;
    config.time_interrupt_priority = Priority::P6;
    config
}

#[cfg(feature = "softdevice")]
pub fn enter_softdevice() {
    SOFTDEVICE.store(true, Ordering::Release);
}

struct CriticalSection;
critical_section::set_impl!(CriticalSection);

#[cfg(feature = "softdevice")]
static SOFTDEVICE: AtomicBool = AtomicBool::new(false);

unsafe impl critical_section::Impl for CriticalSection {
    unsafe fn acquire() -> u32 {
        #[cfg(feature = "softdevice")]
        if SOFTDEVICE.load(Ordering::Acquire) {
            let previous = basepri::read();
            basepri_max::write(5 << 5);
            return 0x100 | u32::from(previous);
        }
        let previous = primask::read_raw();
        interrupt::disable();
        previous
    }

    unsafe fn release(previous: u32) {
        #[cfg(feature = "softdevice")]
        if previous & 0x100 != 0 {
            unsafe { basepri::write(previous as u8) }
            return;
        }
        unsafe { primask::write_raw(previous) };
    }
}

/// # Safety
/// Arguments and buffers must satisfy the running SoftDevice's SVC ABI.
pub unsafe fn svc<const ID: u8>(mut a: u32, b: u32, c: u32, d: u32) -> Result<(), u32> {
    unsafe {
        core::arch::asm!("svc {id}", id = const ID,
            inout("r0") a, inlateout("r1") b => _, inlateout("r2") c => _, inlateout("r3") d => _,
            lateout("r12") _);
    }
    if a == 0 { Ok(()) } else { Err(a) }
}
