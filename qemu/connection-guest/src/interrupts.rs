use super::{asm, fail, get, print, put, redirect, word};

const VTOR: usize = 0xe000ed08;
const ENABLE: usize = 0xe000e100;
const DISABLE: usize = 0xe000e180;
const PEND: usize = 0xe000e200;
const PRIORITY: usize = 0xe000e400;
const COUNT: usize = if cfg!(feature = "historical") {
    0x2001a000
} else {
    0x20001000
};
const ARRIVAL: usize = COUNT + 9;
const MASKED: usize = COUNT + 10;
const DURING: usize = COUNT + 11;
const IRQ: [usize; 8] = [0, 1, 4, 17, 25, 26, 35, 39];

extern "C" fn record<const LINE: u8>() {
    let exception: u32;
    unsafe { asm!("mrs {}, IPSR", out(reg) exception) };
    let n = get(COUNT);
    if n >= 8 || exception != 16 + u32::from(LINE) {
        fail(b"IRQ route\0");
    }
    put(COUNT + 1 + usize::from(n), LINE);
    put(COUNT, n + 1);
    if n == 0 && get(ARRIVAL) != 0 {
        let line = usize::from(get(ARRIVAL) - 1);
        if get(MASKED) != 0 {
            unsafe { asm!("cpsid i") };
        }
        for _ in 0..2 {
            mask(line, PEND);
            unsafe { asm!("dsb", "isb") };
        }
        unsafe { asm!("cpsie i", "dsb", "isb") };
        put(DURING, get(COUNT) - 1);
    }
}

fn mask(line: usize, register: usize) {
    word(register + 4 * (line / 32), 1 << (line % 32));
}

fn nested() {
    let mut runs = 0;
    let mut repeated = 0;
    for first in IRQ {
        for second in IRQ {
            for active in 0..8 {
                for incoming in 0..8 {
                    if first == second && active != incoming {
                        continue;
                    }
                    put(PRIORITY + first, active << 5);
                    put(PRIORITY + second, incoming << 5);
                    for masked in [false, true] {
                        put(COUNT, 0);
                        put(ARRIVAL, second as u8 + 1);
                        put(MASKED, masked.into());
                        put(DURING, 255);
                        mask(first, PEND);
                        unsafe { asm!("dsb", "isb") };
                        let preempt = incoming < active;
                        let deliveries = if preempt && !masked { 2 } else { 1 };
                        if get(DURING) != if preempt { deliveries } else { 0 }
                            || get(COUNT) != deliveries + 1
                            || get(COUNT + 1) != first as u8
                            || (0..deliveries)
                                .any(|i| get(COUNT + 2 + usize::from(i)) != second as u8)
                        {
                            fail(b"nested IRQ delivery\0");
                        }
                        runs += 1;
                        repeated += u32::from(deliveries == 2);
                    }
                }
            }
        }
    }
    if runs != 7296 || repeated != 1568 {
        fail(b"IRQ coverage\0");
    }
    print(b"interrupts matched 7296 nested pairs with 1568 double deliveries\n\0");
}

pub(super) fn exercise() {
    for (irq, handler) in [
        (0, record::<0> as *const ()),
        (4, record::<4> as *const ()),
        (17, record::<17> as *const ()),
        (22, record::<22> as *const ()),
        (36, record::<36> as *const ()),
        (35, record::<35> as *const ()),
        (39, record::<39> as *const ()),
    ] {
        word(0x2e040 + irq * 4, handler as u32);
    }
    redirect(0x2af08, record::<1> as *const ());
    redirect(0x2ba5c, record::<25> as *const ());
    redirect(0x28a98, record::<26> as *const ());
    #[cfg(not(feature = "historical"))]
    word(VTOR, 0x27000);
    unsafe { asm!("dsb", "isb") };
    for line in [22, 36] {
        put(COUNT, 0);
        put(ARRIVAL, 0);
        put(PRIORITY + line, 6 << 5);
        mask(line, ENABLE);
        mask(line, PEND);
        unsafe { asm!("dsb", "isb") };
        if get(COUNT) != 1 || get(COUNT + 1) != line as u8 {
            fail(b"radio event route\0");
        }
        mask(line, DISABLE);
    }
    print(b"radio event routes matched SWI2 and RTC2\n\0");
    for line in IRQ {
        mask(line, ENABLE);
    }
    put(ARRIVAL, 0);
    for threshold in 0u8..8 {
        for assignment in 0u16..512 {
            let priority = [
                6,
                assignment & 7,
                6,
                6,
                (assignment >> 3) & 7,
                (assignment >> 6) & 7,
                6,
                2,
            ];
            unsafe { asm!("cpsid i") };
            put(COUNT, 0);
            for (line, p) in IRQ.into_iter().zip(priority) {
                put(PRIORITY + line, (p as u8) << 5);
                mask(line, PEND);
            }
            unsafe { asm!("dsb", "isb") };
            if get(COUNT) != 0 {
                fail(b"IRQ mask\0");
            }
            unsafe { asm!("msr BASEPRI, {}", in(reg) u32::from(threshold)<<5) };
            unsafe { asm!("cpsie i", "dsb", "isb") };
            let expected = priority
                .iter()
                .filter(|&&p| threshold == 0 || p < u16::from(threshold))
                .count();
            if usize::from(get(COUNT)) != expected {
                fail(b"IRQ threshold\0");
            }
            unsafe { asm!("msr BASEPRI, {}", "dsb", "isb", in(reg) 0u32) };
            if get(COUNT) != 8 {
                fail(b"IRQ missing\0");
            }
            let mut i = 1;
            for p in 0..8 {
                for (line, level) in IRQ.into_iter().zip(priority) {
                    if p == level {
                        if usize::from(get(COUNT + i)) != line {
                            fail(b"IRQ order\0");
                        }
                        i += 1;
                    }
                }
            }
        }
    }
    nested();
    for line in IRQ {
        mask(line, DISABLE);
    }
    word(VTOR, 0);
    unsafe { asm!("dsb", "isb") };
    print(b"interrupts matched 4096 masked bursts and 32768 vector routes\n\0");
}
