#[cfg(feature = "radio-trial")]
pub fn enter_ble() -> bool {
    use cortex_m::register::{basepri, primask};
    use embassy_nrf::interrupt::{self, InterruptExt, Priority};
    if primask::read().is_inactive() || basepri::read() != 0 {
        return false;
    }
    for irq in [interrupt::RTC1, interrupt::TWISPI1, interrupt::SPI2] {
        if irq.is_enabled() && (irq.get_priority() as u8) < Priority::P5 as u8 {
            return false;
        }
    }
    mcu_nrf52::enter_softdevice();
    true
}
