use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use cortex_m::{
    interrupt::{Mutex, free},
    peripheral::{SYST, syst::SystClkSource},
};
use embassy_nrf::interrupt::{self, InterruptExt, Priority};

static TIMER: Mutex<RefCell<Option<SYST>>> = Mutex::new(RefCell::new(None));
pub static ONE: AtomicBool = AtomicBool::new(false);
pub static TWO: AtomicBool = AtomicBool::new(false);
pub static LATE_ONE: AtomicBool = AtomicBool::new(false);

#[cortex_m_rt::interrupt]
fn TWISPI1() {
    ONE.store(true, Relaxed);
}

#[cortex_m_rt::interrupt]
fn GPIOTE() {
    TWO.store(true, Relaxed);
}

#[cortex_m_rt::exception]
fn SysTick() {
    free(|cs| {
        TIMER
            .borrow(cs)
            .borrow_mut()
            .as_mut()
            .unwrap()
            .disable_counter()
    });
    let late = if LATE_ONE.load(Relaxed) { &ONE } else { &TWO };
    late.store(true, Relaxed);
}

pub fn init() {
    let mut timer = cortex_m::Peripherals::take().unwrap().SYST;
    timer.set_clock_source(SystClkSource::Core);
    timer.enable_interrupt();
    free(|cs| TIMER.borrow(cs).replace(Some(timer)));
    for irq in [interrupt::TWISPI1, interrupt::GPIOTE] {
        irq.set_priority(Priority::P6);
        // Both replay vectors only set their completion flag.
        unsafe { irq.enable() };
    }
}

pub fn schedule(reload: u32) {
    free(|cs| {
        let mut timer = TIMER.borrow(cs).borrow_mut();
        let timer = timer.as_mut().unwrap();
        timer.set_reload(reload);
        timer.clear_current();
        timer.enable_counter();
    });
}
