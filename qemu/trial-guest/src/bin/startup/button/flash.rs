use super::{MODE, PAGE, RECORD, patch, prepare, read, setup, step, write};
use crate::{FULL, RF, STATE, exit, loader};
use core::arch::naked_asm;

const NVMC: usize = 0x21e000;
const CONFIG: usize = NVMC + 0x504;
const ERASE: usize = NVMC + 0x508;
const LOG: usize = 0x20041000;
const BEFORE: usize = 0x380000;
const MBR: usize = 0xff8;
const EMPTY: u32 = u32::MAX;
const PARAMS: usize = 0x7e000;
const RESET: u32 = 0xa81;
const CLEAR: [u32; 4] = [1, 16, 0x4ecb3738, 0];

pub fn snapshot() {
    for at in (4..0x80000).step_by(4) {
        write(BEFORE + at, read(at));
    }
}

pub fn unchanged() {
    for at in (4..0x80000).step_by(4) {
        assert_eq!(read(at), read(BEFORE + at));
    }
}

#[unsafe(naked)]
unsafe extern "C" fn load_record(entry: u32) {
    naked_asm!(
        "push.w {{r4-r11,lr}}",
        "ldr r1,=0x20042000",
        "str sp,[r1]",
        "ldr sp,=0x20000400",
        "bx r0"
    )
}

#[unsafe(naked)]
unsafe extern "C" fn resume() {
    naked_asm!(
        "ldr r3,=0x20042000",
        "str r1,[r3,#4]",
        "str r2,[r3,#8]",
        "ldr sp,[r3]",
        "pop.w {{r4-r11,pc}}"
    )
}

pub(super) fn replace(at: usize, old: u32, new: u32) {
    assert_eq!(read(at), old);
    write(at, new);
}

pub(super) fn redirect_reset() {
    // Guest RAM models UICR, NVMC, FICR, watchdog, interrupt and RTC registers.
    replace(0x41c, 0x2610f04f, 0x1600f44f);
    patch(0x11a, 0xf04f, 0xf44f);
    patch(0x11c, 0x2210, 0x1200);
    write(0x200014, 0x77000);
    write(0x200018, 0x7e000);
    replace(0x5ec, 0x4001e400, (NVMC + 0x400) as u32);
    replace(0x5f0, 0x4001e504, CONFIG as u32);
    write(NVMC + 0x400, 1);
    for at in [0x77340, 0x7b53c] {
        replace(at, 0x5380f04f, 0x1300f44f);
    }
    replace(0x7b888, 0x40010000, 0x210000);
    replace(0x7b88c, 0xe000e100, 0x241000);
    replace(0x78774, 0x40011000, 0x220000);
    // The RTC1 base address spans two instructions.
    replace(0x7b690, 0x4180f101, 0x1108f44f);
    replace(0x7b694, 0x216ff5a1, 0xbf00bf00);
}

fn reset_paths() {
    redirect_reset();
    replace(0x4f0, 0x8f4ff3bf, 0xf000f8df);
    write(0x4f4, resume as *const () as u32);
    replace(0x7b76c, 0x4d586823, 0xf000f8df);
    write(0x7b770, resume as *const () as u32);
    for at in (PARAMS..PAGE + 4096).step_by(4) {
        write(at, EMPTY);
    }
    // Unsupported commands and stalled mirror comparisons would otherwise block the replay.
    patch(0x49c, 0xb130, 0xb170);
    replace(0x4bc, 0x4628e7fe, 0xf000f8df);
    write(0x4c0, resume as *const () as u32);
    for params in [EMPTY, 0x7e000, 0x76000] {
        let page = if params == EMPTY {
            PARAMS
        } else {
            params as usize
        };
        write(MBR + 4, params);
        write(page + 4, 0xffffffaa);
        for (checksum, mismatch, erase) in [
            (0, None, true),
            (EMPTY, Some(0xa0), true),
            (EMPTY, Some(0xbc), false),
            (EMPTY, None, false),
        ] {
            write(page, checksum);
            for at in (page + 0x80..page + 0xc0).step_by(4) {
                write(at, EMPTY);
            }
            if let Some(offset) = mismatch {
                write(page + offset, 0);
            }
            write(0x20000000, 0);
            write(ERASE, 0);
            snapshot();
            unsafe {
                load_record(RESET);
            }
            assert_eq!(read(ERASE), if erase { page as u32 } else { 0 });
            if mismatch == Some(0xbc) {
                assert_eq!(read(0x20042004), page as u32 + 0xbc);
                assert_eq!(read(0x20042008), page as u32 + 0x84);
            }
            assert_eq!(read(0x20000000), 0);
            assert_eq!(read(CONFIG), 0);
            unchanged();
        }
        write(page + 4, EMPTY);
    }
    write(ERASE, 0);
}

#[unsafe(naked)]
unsafe extern "C" fn ready() {
    naked_asm!(
        "push {{r0-r3,r12,lr}}",
        "mov r0,lr",
        "mov r1,r4",
        "bl {}",
        "pop {{r0-r3,r12,pc}}",
        sym event
    )
}

extern "C" fn event(return_pc: u32, index: usize) {
    let addr = match return_pc & !1 {
        0x7b72e => {
            assert_eq!(read(MBR), 0x77000);
            MBR
        }
        0x7b760 => {
            assert_eq!(read(MBR + 4), 0x7e000);
            MBR + 4
        }
        0x7866a => {
            assert_eq!(read(CONFIG), 2);
            assert_eq!(read(ERASE), PAGE as u32);
            for at in (PAGE..PAGE + 4096).step_by(4) {
                write(at, EMPTY);
            }
            ERASE
        }
        0x786b6 => {
            assert!(index < 4);
            assert_eq!(read(PAGE + index * 4), CLEAR[index]);
            PAGE + index * 4
        }
        _ => exit(201),
    };
    if addr != ERASE {
        assert_eq!(read(CONFIG), 1);
    }
    let n = read(LOG) as usize;
    assert!(n < 7);
    write(LOG + 4 + n * 4, addr as u32);
    write(LOG, n as u32 + 1);
}

pub(super) fn boot(pressed: bool, request: u32, repair: bool) {
    let pending = request != 0;
    write(0x20000000, 0);
    write(ERASE, 0);
    write(LOG, 0);
    snapshot();
    // A lower pointer cannot select this image through the MBR.
    let reset = read(MBR) != 0x75000;
    unsafe {
        load_record(if reset { RESET } else { 0x7b6d7 });
    }
    if reset {
        assert_eq!(read(0x20000000), 0x77000);
    }
    assert_eq!(read(ERASE), 0);
    setup();
    let mut n = 0;
    for (addr, value) in [(MBR, 0x77000), (MBR + 4, 0x7e000)] {
        if read(BEFORE + addr) == EMPTY {
            n += 1;
            assert_eq!(read(LOG + n * 4), addr as u32);
            write(BEFORE + addr, value);
        }
    }
    assert_eq!(read(LOG), n as u32);
    assert_eq!(read(CONFIG), 0);
    assert_eq!(read(RECORD + 20), request);
    unchanged();
    assert!(!step(0, false));
    assert!(!step(1, pressed));
    if !pending {
        assert!(!step(3277, pressed));
    }
    assert_eq!(read(ERASE), if repair { PAGE as u32 } else { 0 });
    assert_eq!(read(MODE), if pending || pressed { 3 } else { 5 });
    if repair {
        for addr in [ERASE, PAGE, PAGE + 4, PAGE + 8, PAGE + 12] {
            n += 1;
            assert_eq!(read(LOG + n * 4), addr as u32);
        }
        for i in 0..1024 {
            write(
                BEFORE + PAGE + 4 * i,
                CLEAR.get(i).copied().unwrap_or(EMPTY),
            );
        }
    }
    assert_eq!(read(LOG), n as u32);
    assert_eq!(read(CONFIG), 0);
    unchanged();
}

extern "C" fn at_rf() -> ! {
    loader::check();
    assert_eq!(read(ERASE), 0);
    assert_eq!(read(LOG), 0);
    assert_eq!(read(CONFIG), 0);
    unchanged();
    if read(STATE) == 2 {
        write(STATE, 3);
        loader::enter(FULL);
    }
    exit(0)
}

pub fn exercise() -> ! {
    prepare();
    reset_paths();
    for at in [0x7b8c8, 0x7867c, 0x786bc] {
        assert_eq!(read(at), 0x4001e000);
        write(at, NVMC as u32);
    }
    assert_eq!(read(0x78640), 0xf8d24a02);
    write(0x78640, 0xf000f8df);
    write(0x78644, ready as *const () as u32);
    #[cfg(not(feature = "rc-replay"))]
    super::software::exercise();
    for base in [EMPTY, 0x77000, 0x75000] {
        for params in [EMPTY, 0x7e000, 0x76000] {
            for (record, request, button_rewrite) in [
                (CLEAR, 0, false),
                ([1, 16, 0xf677505d, 1], 1, true),
                ([1, 16, 0xe4c2ffb3, 2], 2, true),
                ([EMPTY; 4], 0, true),
                ([2, 16, 0, 1], 0, true),
                ([1, 12, 0, 1], 0, true),
                ([1, 16, 0xf677505c, 1], 0, true),
                ([1, 16, 0, 0], 0, false),
                ([1, EMPTY, EMPTY, EMPTY], 0, true),
                ([1, 16, EMPTY, EMPTY], 0, true),
                ([1, 16, CLEAR[2], EMPTY], 0, true),
            ] {
                for pressed in [false, true] {
                    write(MBR, base);
                    write(MBR + 4, params);
                    for (i, word) in record.into_iter().enumerate() {
                        write(PAGE + 4 * i, word);
                    }
                    if record != [EMPTY; 4] {
                        write(PAGE + 16, 0x12345678);
                        write(PAGE + 4092, 0xabcdef01);
                    }
                    boot(
                        pressed,
                        request,
                        request != 0 || (pressed && button_rewrite),
                    );
                    boot(false, 0, false);
                }
            }
        }
    }
    write(MBR, 0x77000);
    write(MBR + 4, 0x7e000);
    loader::prepare();
    assert_eq!(read(RF + 4), 0x287f5);
    write(0x287f4, 0xf000f8df);
    write(0x287f8, at_rf as *const () as u32);
    snapshot();
    loader::enter(0)
}
