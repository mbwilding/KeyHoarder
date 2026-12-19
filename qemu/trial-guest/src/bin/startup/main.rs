#![no_std]
#![no_main]

#[cfg(feature = "historical")]
mod button;
#[cfg(feature = "historical")]
mod clocks;
#[cfg(all(feature = "historical", not(feature = "rc-replay")))]
mod descriptors;
#[cfg(feature = "historical")]
mod loader;
#[cfg(all(feature = "historical", not(feature = "rc-replay")))]
mod pages;
mod rf;

use core::{
    arch::{asm, naked_asm},
    ptr::{read_volatile, write_volatile},
};

include!(env!("TRIAL_SYMBOLS"));

const RF: usize = 0x27000;
const APP: usize = 0x2e000;
const VTOR: usize = 0xe000ed08;
const CPACR: usize = 0xe000ed88;
const HANDOFF: usize = 0x28591;
const STATE: usize = 0x20040000;

fn read(at: usize) -> u32 {
    unsafe { read_volatile(at as *const u32) }
}
fn write(at: usize, value: u32) {
    unsafe { write_volatile(at as *mut u32, value) }
}

#[unsafe(no_mangle)]
pub extern "C" fn start() -> ! {
    #[cfg(feature = "historical")]
    #[cfg(not(feature = "rc-replay"))]
    if read(STATE) == 1 {
        pages::identify();
        exit(0);
    }
    #[cfg(feature = "historical")]
    if read(STATE) == 2 {
        button::flash::exercise();
    }
    #[cfg(feature = "historical")]
    if matches!(read(STATE), 13 | 14) {
        button::watchdog::test_guard();
    }
    let entry = MAIN & !1;
    let literal = (entry + 7) & !3;
    assert!((APP + 256..SIDATA - 8).contains(&entry));
    assert_eq!(read(APP), 0x20020000);
    assert_eq!(read(RF), 0x20009400);
    assert_eq!(SDATA, 0x20009400);
    assert_eq!(EDATA, SBSS);
    assert!(SDATA < EDATA && SBSS < EBSS && EBSS < 0x20020000);
    #[cfg(feature = "historical")]
    {
        loader::prepare();
        if !button::watchdog::selected() {
            button::exercise();
            #[cfg(not(feature = "rc-replay"))]
            pages::exercise();
        }
        rf::redirect();
        if clocks::selected() {
            button::watchdog::exercise();
        }
    }
    unsafe {
        write_volatile(entry as *mut u16, 0xf8df);
        write_volatile(
            (entry + 2) as *mut u16,
            0xf000 | (literal - (entry & !3) - 4) as u16,
        );
    }
    write(literal, record as *const () as u32);
    #[cfg(feature = "historical")]
    if button::watchdog::selected() {
        button::watchdog::exercise();
    } else {
        enter(TRACED);
    }
    #[cfg(not(feature = "historical"))]
    {
        write(VTOR, RF as u32);
        enter(0)
    }
}

const DIRECT: u32 = 2 * 8 * 2;
const FULL: u32 = 5 * 2 * DIRECT;
const TRACED: u32 = DIRECT + FULL;

fn basepri(case: u32) -> u32 {
    ((case >> 1) & 7) << 5
}

fn fill(case: u32) -> u32 {
    if case & 16 == 0 {
        0xa5a5a5a5
    } else {
        0x5a5a5a5a
    }
}

fn inputs(case: u32) -> (u32, u32) {
    let variant = ((case - DIRECT) % FULL) / DIRECT;
    (variant / 2, variant & 1)
}

fn enter(case: u32) -> ! {
    if case == DIRECT {
        rf::redirect();
    }
    if case == TRACED {
        rf::install_samples();
    }
    if case >= TRACED {
        rf::clear_samples();
    }
    let full = case >= DIRECT;
    if full {
        let (profile, reset) = inputs(case);
        rf::prepare(profile, reset);
    }
    #[cfg(not(feature = "historical"))]
    let target = if full { read(RF + 4) as usize } else { HANDOFF };
    write(STATE, case);
    write(CPACR, 0);
    let pattern = fill(case);
    let bottom = if full { 0x20005978 } else { SDATA - 32 };
    for addr in (bottom..EBSS).step_by(4) {
        write(addr, pattern);
    }
    #[cfg(feature = "historical")]
    loader::enter(case - TRACED);
    #[cfg(not(feature = "historical"))]
    unsafe {
        asm!(
            "dsb","isb",
            "msr BASEPRI, r0","msr PRIMASK, r1","msr MSP, r2","bx r3",
            in("r0") basepri(case),in("r1") case & 1,in("r2") read(RF),in("r3") target,
            options(noreturn)
        )
    }
}

#[unsafe(naked)]
unsafe extern "C" fn record() -> ! {
    naked_asm!(
        "mrs r0, MSP","mrs r1, PRIMASK","mrs r2, BASEPRI","mrs r3, CONTROL",
        "ldr r4, =0x200c0000","msr MSP, r4","b {check}",check=sym check
    )
}

extern "C" fn check(stack: u32, mask: u32, priority: u32, control: u32) -> ! {
    let case = read(STATE);
    assert_eq!(stack, read(APP));
    if cfg!(feature = "historical") {
        assert_eq!((mask, priority), (0, 0));
    } else {
        assert_eq!(mask, case & 1);
        assert_eq!(priority, basepri(case));
    }
    assert_eq!(control & 3, 0);
    #[cfg(feature = "historical")]
    loader::check();
    #[cfg(not(feature = "historical"))]
    assert_eq!(read(VTOR), RF as u32);
    assert_eq!(read(CPACR) & 0xf00000, 0xf00000);
    #[cfg(feature = "historical")]
    if button::watchdog::selected() {
        button::watchdog::finish();
    }
    if case >= TRACED {
        rf::check_samples(mask, priority);
    }
    if case >= DIRECT {
        let (profile, reset) = inputs(case);
        rf::check(profile, reset);
    } else {
        for addr in (SDATA - 32..SDATA - 8).step_by(4) {
            assert_eq!(read(addr), fill(case));
        }
        assert_eq!(read(SDATA - 8), HANDOFF as u32);
    }
    for addr in (SDATA..EDATA).step_by(4) {
        assert_eq!(read(addr), read(SIDATA + addr - SDATA));
    }
    for addr in (SBSS..EBSS).step_by(4) {
        assert_eq!(read(addr), 0);
    }
    if case + 1
        < TRACED
            + if cfg!(feature = "historical") {
                2 * FULL
            } else {
                FULL
            }
    {
        enter(case + 1);
    }
    exit(0)
}

fn exit(status: u32) -> ! {
    let args = [0x20026u32, status];
    unsafe { asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn)) }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    exit(info.location().map_or(1, |location| location.line()))
}
