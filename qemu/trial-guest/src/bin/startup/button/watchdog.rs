use super::{
    GPIO, PAGE, RTC,
    flash::{redirect_reset, replace},
    patch, read, redirect, write,
};
use crate::{RF, STATE, asm, exit, rf};

const WDT: usize = 0x210000;
const POWER: usize = 0x200000;
const POLLS: usize = 0x20045000;
const CDC: usize = 0x20007b14;
const START_POLL: u32 = 20;
const RUNSTATUS: usize = WDT + 0x400;
const CRV: usize = WDT + 0x504;
const RREN: usize = WDT + 0x508;
const CONFIG: usize = WDT + 0x50c;
const RR: usize = WDT + 0x600;
const MPU: usize = 0xe000ed90;
const TASKS_START: usize = 0x40010000;
const READ_ONLY_32_BYTES: u32 = (6 << 24) | (4 << 1) | 1;
const MAGIC: u32 = 0x6e524635;

pub fn selected() -> bool {
    (4..=12).contains(&read(STATE))
}

fn button() -> bool {
    read(STATE) >= 10
}

fn initial_channels() -> u32 {
    [0, 1, 4][((read(STATE) - 4) % 3) as usize]
}

extern "C" fn tick() {
    #[cfg(feature = "rc-replay")]
    if read(0x241100) & (1 << 20) != 0 {
        write(0x241100, 0);
        let irq = read(0x77090);
        assert_eq!(irq, 0x7c2f5);
        let handler: unsafe extern "C" fn() = unsafe { core::mem::transmute(irq) };
        unsafe { handler() };
    }
    let n = read(POLLS);
    assert!(n < START_POLL + 2);
    check(MAGIC);
    write(RR, 0);
    write(POLLS, n + 1);
    if button() {
        let mode = read(0x20008374 + 16) as usize;
        if (2..=START_POLL).contains(&n) {
            assert_eq!(read(mode) & 255, 3);
            write(GPIO + 0x510, 1 << 18);
        }
        if n == START_POLL {
            write(CDC + 24, 0x01010000);
            let input = read(read(CDC + 8) as usize + 8) as usize;
            let enqueue: unsafe extern "C" fn(usize, *const u8, usize) -> u32 =
                unsafe { core::mem::transmute(0x79b3busize) };
            assert_eq!(unsafe { enqueue(input, b"S#".as_ptr(), 2) }, 0);
        }
    }
    write(
        RTC + 0x504,
        if n == 0 && button() {
            1
        } else {
            (n + 1) * 4000
        },
    );
}

fn guard() {
    assert!(read(MPU) & 0xff00 >= 0x200);
    assert_eq!(read(MPU + 4), 0);
    for (region, base) in [(1, TASKS_START), (0, WDT)] {
        write(MPU + 8, region);
        write(MPU + 12, base as u32);
        write(MPU + 16, READ_ONLY_32_BYTES);
    }
    write(MPU + 4, 5);
    unsafe {
        asm!("dsb", "isb");
    }
}

fn fault_target() -> usize {
    if read(STATE) == 13 { WDT } else { TASKS_START }
}

extern "C" fn blocked() -> ! {
    assert_eq!(read(0xe000ed28) & 0xff, 0x82);
    assert_eq!(read(0xe000ed34), fault_target() as u32);
    exit(0)
}

pub fn test_guard() -> ! {
    let vectors = 0x20046000;
    write(vectors + 12, blocked as *const () as u32);
    write(crate::VTOR, vectors as u32);
    guard();
    write(fault_target(), 1);
    exit(1)
}

pub fn exercise() -> ! {
    redirect_reset();
    #[cfg(feature = "rc-replay")]
    {
        replace(0x78a30, 0xe000e100, 0x241000);
        replace(0x7c59c, 0x40011000, RTC as u32);
        replace(0x7c5a0, 0xe000e100, 0x241000);
    }
    write(RTC + 0x508, 45);
    redirect();
    for at in [0x78970, 0x78c30, 0x78d4c, 0x79398, 0x7bcb0, 0x7ca70] {
        replace(at, TASKS_START as u32, WDT as u32);
    }
    for at in [0x78a2c, 0x78af4] {
        replace(at, 0x40011000, RTC as u32);
    }
    for at in [0x7894a, 0x7b974, 0x7ba72] {
        patch(at, 0xf04f, 0xf44f);
        patch(at + 2, 0x4280, 0x1200);
    }
    for at in [0x7babc, 0x78f60, 0x7b16e, 0x7bb36, 0x793ac] {
        patch(at, 0xf04f, 0xf44f);
        patch(at + 2, 0x4380, 0x1300);
    }
    replace(0x78208, 0x4080f100, 0x1000f500);
    replace(0x7bfe8, 0x40006000, 0x206000);
    for at in [
        0x7ab4c, 0x797b0, 0x795e8, 0x794f8, 0x79578, 0x7a680, 0x7a6b0, 0x782b8, 0x796d8,
    ] {
        replace(at, 0x40027000, 0x240000);
    }
    replace(0x781dc, 0x4080f100, 0x1000f500);
    replace(0x7b980, 0x5280f04f, 0x1280f44f);
    // Each idle wait advances the simulated RTC and records the preceding watchdog reload.
    replace(0x77808, 0x4d0fb570, 0xf000f8df);
    write(0x7780c, tick as *const () as u32);
    write(0xff8, 0x77000);
    write(0xffc, 0x7e000);
    for (i, v) in [1, 16, 0x4ecb3738, 0].into_iter().enumerate() {
        write(PAGE + i * 4, v);
    }
    write(GPIO + 0x510, if button() { 0 } else { 1 << 18 });
    write(POWER + 0x418, 1 << 16);
    write(POWER + 0x914, 0x40);
    if read(STATE) >= 7 {
        write(POWER + 0x438, 3);
    }
    write(RUNSTATUS, (initial_channels() != 0) as u32);
    write(CRV, 0x8000);
    write(RREN, initial_channels());
    write(CONFIG, 1);
    replace(0x1004, 0x25fe1, at_s140 as *const () as u32);
    replace(RF + 4, 0x287f5, at_rf as *const () as u32);
    rf::prepare(0, 0);
    if crate::clocks::selected() {
        crate::clocks::prepare();
    }
    guard();
    unsafe { asm!("ldr sp,=0x20000400", "ldr pc,=0xa81", options(noreturn)) }
}

fn check(feed: u32) {
    assert_eq!(read(RTC + 4), 1);
    assert_eq!(read(RTC + 8), 1);
    assert_eq!(read(RTC + 0x508), 0);
    assert_eq!(read(MPU + 4), 5);
    assert_eq!(read(MPU + 12) & !31, WDT as u32);
    assert_eq!(read(MPU + 16), READ_ONLY_32_BYTES);
    assert_eq!(read(WDT), 0);
    assert_eq!(read(RUNSTATUS), (initial_channels() != 0) as u32);
    assert_eq!(read(CRV), 0x10000);
    assert_eq!(read(RREN), initial_channels() | 1);
    assert_eq!(read(CONFIG), 0);
    assert_eq!(read(RR), feed);
    for ch in 1..8 {
        assert_eq!(read(RR + 4 * ch), 0);
    }
}

extern "C" fn at_s140() -> ! {
    assert_eq!(read(POLLS), if button() { START_POLL + 2 } else { 2 });
    check(MAGIC);
    write(RR, 0);
    crate::clocks::handoff(1);
    write(0x1004, 0x25fe1);
    unsafe { asm!("ldr sp,=0x200013c0", "ldr pc,=0x25fe1", options(noreturn)) }
}

extern "C" fn at_rf() -> ! {
    check(0);
    crate::clocks::handoff(2);
    write(RF + 4, 0x287f5);
    unsafe { asm!("ldr sp,=0x20009400", "ldr pc,=0x287f5", options(noreturn)) }
}

pub fn finish() -> ! {
    check(0);
    exit(0)
}
