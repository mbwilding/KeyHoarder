use super::{RF, VTOR, asm, basepri, read, write};

const FORWARD: usize = 0x20000000;
const POWER: usize = 0x200914;
const ICACHE: usize = 0x21e540;

pub fn prepare() {
    assert_eq!(read(0x26030), 0x40000914);
    assert_eq!(read(0x2fd8), 0x4001e540);
    write(0x26030, POWER as u32);
    write(0x2fd8, ICACHE as u32);
    write(VTOR, 0);
}

pub fn enter(case: u32) -> ! {
    write(FORWARD, 0x77000);
    write(FORWARD + 4, 0);
    write(POWER, 0x40);
    write(ICACHE, 0);
    write(0x2000005c, 0xcafebabe);
    let real_svc = case < super::FULL;
    let mask = if real_svc { 0 } else { case & 1 };
    if real_svc {
        write(0xe000e180, 1);
        write(0xe000e200, case & 1);
    }
    unsafe {
        asm!(
            "dsb","isb",
            "msr BASEPRI, r1","msr PRIMASK, r2","msr MSP, r3","bx r5",
            in("r0") 7u32,in("r1") basepri(case),in("r2") mask,
            in("r3") 0x2001ffc0u32,in("r4") 0x1000u32,
            in("r5") if real_svc {0x7c1f3u32} else {0x7c21f},
            options(noreturn)
        )
    }
}

pub fn check() {
    assert_eq!(read(0xe000e200) & 1, 0);
    assert_eq!(read(VTOR), 0);
    assert_eq!(read(FORWARD), 0x1000);
    assert_eq!(read(FORWARD + 4), RF as u32);
    assert_eq!(read(POWER), 0x43);
    assert_eq!(read(ICACHE), 1);
    assert_eq!(read(0x2000005c), 0);
}
