//! Experimental clock adoption for the pinned nRF52833 build.
use crate::pac::{
    CLOCK, WDT,
    clock::vals::{HfclkstatSrc, Lfclksrc},
};

const LIMIT: usize = 256;

#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Fault {
    Watchdog = 1,
    Source,
    LowFrequency,
    HighFrequency,
    LostClock,
    RtcClear,
    RtcProgress,
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
extern "C" fn neuron_clock_fault(_reason: u32) -> ! {
    core::arch::naked_asm!("2:", "wfe", "b 2b")
}

fn stop(reason: Fault) -> ! {
    neuron_clock_fault(reason as u32)
}

pub(crate) fn wait(reason: Fault, mut ready: impl FnMut() -> bool) {
    let cycles = match reason {
        Fault::LowFrequency => 128_000,
        Fault::HighFrequency => 6_400,
        _ => 64,
    };
    for n in 0..LIMIT {
        if n != 0 {
            cortex_m::asm::delay(cycles);
        }
        if ready() {
            return;
        }
    }
    stop(reason)
}

fn hf_ready() -> bool {
    let status = CLOCK.hfclkstat().read();
    status.state() && status.src() == HfclkstatSrc::Xtal
}

fn lf_ready() -> bool {
    let status = CLOCK.lfclkstat().read();
    if status.state() && !matches!(status.src(), Lfclksrc::Rc | Lfclksrc::Xtal) {
        stop(Fault::Source);
    }
    status.state()
}

/// Check ownership and establish clocks before entering the modified HAL.
pub fn prepare() {
    if WDT.runstatus().read().runstatus() {
        stop(Fault::Watchdog);
    }
    CLOCK.intenclr().write(|w| {
        w.set_hfclkstarted(true);
        w.set_lfclkstarted(true);
    });
    if !lf_ready() {
        if !CLOCK.lfclkrun().read().status() {
            CLOCK.lfclksrc().write(|w| w.set_src(Lfclksrc::Rc));
            CLOCK.tasks_lfclkstart().write_value(1);
        }
        wait(Fault::LowFrequency, lf_ready);
    }
    if !hf_ready() {
        if !CLOCK.hfclkrun().read().status() {
            CLOCK.tasks_hfclkstart().write_value(1);
        }
        wait(Fault::HighFrequency, hf_ready);
    }
    verify();
}

pub(crate) fn verify() {
    if !hf_ready() || !lf_ready() {
        stop(Fault::LostClock);
    }
}
