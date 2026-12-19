use super::{RF, read, write};
use core::arch::naked_asm;
use core::ptr::{read_volatile, write_volatile};

const FACTORY: usize = 0x100000;
const POWER: usize = 0x200000;
const TRIM: usize = 0x20c000;
const CUSTOMER: usize = 0x300000;
const MARKER: u32 = 0xfeedface;

pub fn redirect() {
    assert_eq!(read(RF + 4), 0x287f5);
    for (addr, before, after) in [
        (0x27350, 0x5380f04fu32, 0x1380f44f),
        (0x28470, 0x4380f04f, 0x1300f44f),
        (0x2848a, 0x5280f04f, 0x1280f44f),
        (0x2851e, 0x4380f04f, 0x1300f44f),
        (0x28548, 0x5380f04fu32, 0x1380f44f),
        (0x28562, 0x2310f04f, 0x1340f44f),
        (0x2856a, 0x4380f04f, 0x1300f44f),
        (0x2857c, 0x4000c000, TRIM as u32),
    ] {
        replace(addr, before, after);
    }
}

pub(crate) fn replace(addr: usize, before: u32, after: u32) {
    for offset in [0, 2] {
        let ptr = (addr + offset) as *mut u16;
        unsafe {
            assert_eq!(read_volatile(ptr), (before >> (offset * 8)) as u16);
            write_volatile(ptr, (after >> (offset * 8)) as u16);
        }
    }
}

const TRIMS: [usize; 17] = [
    0x520, 0x524, 0x528, 0x52c, 0x530, 0x534, 0x540, 0x544, 0x548, 0x54c, 0x550, 0x554, 0x560,
    0x564, 0x568, 0x56c, 0x570,
];

pub fn prepare(profile: u32, reset: u32) {
    write(FACTORY + 0x130, if profile == 0 { 0 } else { 13 });
    write(FACTORY + 0x134, profile.saturating_sub(1));
    write(CUSTOMER + 0x208, 1);
    for offset in [0x10c, 0x110, 0x538, 0x558] {
        write(POWER + offset, MARKER);
    }
    write(POWER + 0x400, reset);
    for (i, offset) in TRIMS.into_iter().enumerate() {
        write(FACTORY + 0x404 + i * 4, i as u32 + 1);
        write(TRIM + offset, MARKER);
    }
}

pub fn check(profile: u32, reset: u32) {
    for offset in [0x10c, 0x110, 0x538] {
        assert_eq!(read(POWER + offset), if profile == 0 { MARKER } else { 0 });
    }
    assert_eq!(
        read(POWER + 0x400),
        if profile != 0 && reset == 1 {
            !1
        } else {
            reset
        }
    );
    assert_eq!(read(POWER + 0x558), if profile >= 3 { 1 } else { MARKER });
    for (i, offset) in TRIMS.into_iter().enumerate() {
        assert_eq!(
            read(TRIM + offset),
            if profile == 0 { MARKER } else { i as u32 + 1 }
        );
    }
    for addr in (0x20005978..0x20005a08).step_by(4) {
        assert_eq!(read(addr), read(0x2cc44 + addr - 0x20005978));
    }
    for addr in (0x20005a08..0x20007f20).step_by(4) {
        assert_eq!(read(addr), 0);
    }
    assert_eq!(read(0x200093fc), 0x272a7);
}

const SAMPLES: usize = 0x20040100;

#[unsafe(naked)]
unsafe extern "C" fn sample<const SLOT: usize, const TARGET: usize>() -> ! {
    naked_asm!(
        "push {{r0-r2}}",
        "mrs r0, PRIMASK",
        "mrs r1, BASEPRI",
        "ldr r2, ={slot}",
        "stm r2!, {{r0,r1}}",
        "pop {{r0-r2}}",
        "ldr pc, ={target}",
        slot = const SAMPLES + 8*SLOT,
        target = const TARGET | 1,
    )
}

pub fn install_samples() {
    for (site, original, probe) in [
        (0x28806, 0xfe2ff7ff, sample::<0, 0x28468> as *const ()),
        (0x2880a, 0xfd25f7fe, sample::<1, 0x27258> as *const ()),
        (0x2729a, 0xf82bf000, sample::<2, 0x272f4> as *const ()),
        (0x272a2, 0xf975f001, sample::<3, 0x28590> as *const ()),
    ] {
        // Positive Thumb BL displacement with S, I1 and I2 clear.
        let delta = ((probe as usize) & !1) - (site + 4);
        assert!(delta < 1 << 22);
        let branch = 0xf800f000 | (delta >> 12) | (((delta >> 1) & 0x7ff) << 16);
        replace(site, original, branch as u32);
    }
}

pub fn clear_samples() {
    for offset in (0..32).step_by(4) {
        write(SAMPLES + offset, MARKER);
    }
}

pub fn check_samples(mask: u32, priority: u32) {
    for offset in (0..32).step_by(8) {
        assert_eq!(read(SAMPLES + offset), mask);
        assert_eq!(read(SAMPLES + offset + 4), priority);
    }
}
