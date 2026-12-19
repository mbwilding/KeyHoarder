use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use dygma_device::diagnostic_wire::Live;
use embassy_nrf::pac::{CLOCK, RTC1};

static PASSES: AtomicU32 = AtomicU32::new(0);
static LAST_TICK: AtomicU32 = AtomicU32::new(0);

pub fn completed() {
    LAST_TICK.store(RTC1.counter().read().0, Relaxed);
    PASSES.store(PASSES.load(Relaxed).wrapping_add(1), Relaxed);
}

pub fn live() -> Live {
    Live {
        counter: RTC1.counter().read().0,
        prescaler: RTC1.prescaler().read().0,
        source: CLOCK.lfclksrc().read().0,
        copy: CLOCK.lfclksrccopy().read().0,
        status: CLOCK.lfclkstat().read().0,
        requested: u32::from(CLOCK.lfclkrun().read().status()),
        passes: PASSES.load(Relaxed),
        last_tick: LAST_TICK.load(Relaxed),
    }
}
