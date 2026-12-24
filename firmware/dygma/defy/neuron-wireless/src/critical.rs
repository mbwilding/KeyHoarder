use cortex_m::{interrupt, register::primask};
#[cfg(all(feature = "radio-trial", not(feature = "rf-typing-trial")))]
use {
    core::sync::atomic::{AtomicBool, Ordering},
    cortex_m::register::{basepri, basepri_max},
};

struct Neuron;
critical_section::set_impl!(Neuron);

#[cfg(all(feature = "radio-trial", not(feature = "rf-typing-trial")))]
static SOFTDEVICE: AtomicBool = AtomicBool::new(false);

#[cfg(all(feature = "radio-trial", not(feature = "rf-typing-trial")))]
pub fn enter_ble() -> bool {
    use embassy_nrf::interrupt::{self, InterruptExt, Priority};
    if primask::read().is_inactive() || basepri::read() != 0 {
        return false;
    }
    for irq in [interrupt::RTC1, interrupt::TWISPI1, interrupt::SPI2] {
        if irq.is_enabled() && (irq.get_priority() as u8) < Priority::P5 as u8 {
            return false;
        }
    }
    SOFTDEVICE.store(true, Ordering::Release);
    true
}

// Only the reset-only RTC2 handler runs above the application mask during pairing.
unsafe impl critical_section::Impl for Neuron {
    unsafe fn acquire() -> u32 {
        #[cfg(all(feature = "radio-trial", not(feature = "rf-typing-trial")))]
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
        #[cfg(all(feature = "radio-trial", not(feature = "rf-typing-trial")))]
        if previous & 0x100 != 0 {
            unsafe { basepri::write(previous as u8) }
            return;
        }
        unsafe { primask::write_raw(previous) };
    }
}
