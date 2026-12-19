use embassy_nrf::interrupt::{self, InterruptExt};

pub(super) fn with_power_masked<T>(f: impl FnOnce() -> T) -> T {
    let irq = interrupt::CLOCK_POWER;
    let enabled = irq.is_enabled();
    irq.disable();
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    let result = f();
    if enabled {
        // Restore the existing binding without dropping pending events.
        unsafe { irq.enable() };
    }
    result
}
