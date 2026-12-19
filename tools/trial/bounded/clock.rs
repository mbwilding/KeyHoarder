//! QEMU-only clock adoption for the pinned nRF52833 build.
use crate::pac::{
    CLOCK, WDT,
    clock::vals::{HfclkstatSrc, Lfclksrc},
};

const LIMIT: usize = 256;

fn stop(reason: &'static [u8]) -> ! {
    let args = [0x20026u32, 0];
    unsafe {
        core::arch::asm!("bkpt 0xab", inout("r0") 4u32 => _, in("r1") reason.as_ptr());
        core::arch::asm!("bkpt 0xab", in("r0") 0x20u32, in("r1") args.as_ptr(), options(noreturn));
    }
}

pub(crate) fn wait(reason: &'static [u8], mut ready: impl FnMut() -> bool) {
    for _ in 0..LIMIT {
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
        stop(b"blocked LF source\n\0");
    }
    status.state()
}

/// Check ownership and establish clocks before entering the modified HAL.
pub fn prepare() {
    if WDT.runstatus().read().runstatus() {
        stop(b"blocked watchdog\n\0");
    }
    if !lf_ready() {
        if !CLOCK.lfclkrun().read().status() {
            CLOCK.lfclksrc().write(|w| w.set_src(Lfclksrc::Rc));
            CLOCK.tasks_lfclkstart().write_value(1);
        }
        wait(b"timeout LF\n\0", lf_ready);
    }
    if !hf_ready() {
        if !CLOCK.hfclkrun().read().status() {
            CLOCK.tasks_hfclkstart().write_value(1);
        }
        wait(b"timeout HF\n\0", hf_ready);
    }
    verify();
}

pub(crate) fn verify() {
    if !hf_ready() || !lf_ready() {
        stop(b"lost clock\n\0");
    }
}
