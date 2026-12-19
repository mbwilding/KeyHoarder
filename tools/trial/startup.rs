#![no_std]
#![no_main]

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
    let entry = MAIN & !1;
    let literal = (entry + 7) & !3;
    assert!((APP + 256..SIDATA - 8).contains(&entry));
    assert_eq!(read(APP), 0x20020000);
    assert_eq!(read(RF), 0x20009400);
    assert_eq!(SDATA, 0x20009400);
    assert_eq!(EDATA, SBSS);
    assert!(SDATA < EDATA && SBSS < EBSS && EBSS < 0x20020000);
    unsafe {
        write_volatile(entry as *mut u16, 0xf8df);
        write_volatile(
            (entry + 2) as *mut u16,
            0xf000 | (literal - (entry & !3) - 4) as u16,
        );
    }
    write(literal, record as *const () as u32);
    write(VTOR, RF as u32);
    enter(0)
}

fn enter(case: u32) -> ! {
    write(STATE, case);
    write(CPACR, 0);
    let pattern = if case & 4 == 0 {
        0xa5a5a5a5
    } else {
        0x5a5a5a5a
    };
    for addr in (SDATA - 32..EBSS).step_by(4) {
        write(addr, pattern);
    }
    unsafe {
        asm!(
            "dsb","isb",
            "msr BASEPRI, r0","msr PRIMASK, r1","msr MSP, r2","bx r3",
            in("r0") (case & 2)<<6,in("r1") case & 1,in("r2") read(RF),in("r3") HANDOFF,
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
    assert_eq!(mask, case & 1);
    assert_eq!(priority, (case & 2) << 6);
    assert_eq!(control & 3, 0);
    assert_eq!(read(VTOR), RF as u32);
    assert_eq!(read(CPACR) & 0xf00000, 0xf00000);
    for addr in (SDATA - 32..SDATA - 8).step_by(4) {
        assert_eq!(
            read(addr),
            if case & 4 == 0 {
                0xa5a5a5a5
            } else {
                0x5a5a5a5a
            }
        );
    }
    assert_eq!(read(SDATA - 8), HANDOFF as u32);
    for addr in (SDATA..EDATA).step_by(4) {
        assert_eq!(read(addr), read(SIDATA + addr - SDATA));
    }
    for addr in (SBSS..EBSS).step_by(4) {
        assert_eq!(read(addr), 0);
    }
    if case < 7 {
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
