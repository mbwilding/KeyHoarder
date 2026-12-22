use super::{APP, SIDATA, STATE, exit, read, write};
use core::arch::naked_asm;

#[path = "bounded/model.rs"]
mod bounded;

#[derive(Clone, Copy)]
#[repr(u32)]
enum Phase {
    N2Source,
    N2Start,
    N2Running,
    ClearHf,
    StartHf,
    WaitHf,
    SelectRc,
    ClearLf,
    StartLf,
    WaitLf,
    ClearRtc,
    StartRtc,
    WaitRtc,
    UsbPower,
}
use Phase::*;

const DELAYED: u32 = 2;
const NO_LF_STATUS: u32 = 3;
const NO_HF_EVENT: u32 = 4;
const NO_LF_EVENT: u32 = 5;
const RTC_BUSY: u32 = 6;
const STALE_HF: u32 = 7;
const FRESH_AFTER_STALE: u32 = 8;
const NO_PRIOR_LF_EVENT: u32 = 9;

const CASE: usize = STATE + 4;
const STAGE: usize = STATE + 8;
const PHASE: usize = STATE + 12;
const POLLS: usize = STATE + 16;
const LAST_PC: usize = STATE + 20;
const RUNNING: u32 = 1 << 16;
const BUDGET: u32 = 4096;
const POWER: usize = 0x200000;
const CLOCK: usize = 0x40000000;
const MPU: usize = 0xe000ed90;
const CFSR: usize = 0xe000ed28;
const HFSR: usize = 0xe000ed2c;
const MMFAR: usize = 0xe000ed34;

pub fn selected() -> bool {
    read(CASE) != 0
}

#[cfg(feature = "rc-replay")]
fn test_mail() -> [u32; 6] {
    use dygma_device::defy::trial::{Mail, Mode, Report, Stage};
    Mail::Result(Report {
        mode: Mode::Ble,
        stage: Stage::COMPLETE,
        result: 0,
        detail: 0x20005000,
    })
    .encode()
}

pub fn prepare() {
    #[cfg(feature = "rc-replay")]
    if crate::RADIO_MAIL != 0 {
        for (i, word) in test_mail().into_iter().enumerate() {
            write(crate::RADIO_MAIL + 4 * i, word);
        }
    }
    #[cfg(feature = "bounded")]
    bounded::install();
    assert!((read(MPU) >> 8) & 255 >= 8);
    assert!(
        (1..=if cfg!(feature = "bounded") {
            bounded::LAST_CASE
        } else {
            9
        })
            .contains(&read(CASE))
    );
    write(POWER + 0x418, 0);
    if matches!(read(CASE), STALE_HF | FRESH_AFTER_STALE) {
        write(POWER + 0x100, 1);
        write(POWER + 0x40c, RUNNING | 1);
    }
    write(12, handler as *const () as u32);
    for (i, (base, size)) in [
        #[cfg(not(feature = "rc-replay"))]
        (POWER, 5),
        #[cfg(feature = "rc-replay")]
        (POWER, 9),
        #[cfg(feature = "rc-replay")]
        (0x220000, 12),
        #[cfg(not(feature = "rc-replay"))]
        (POWER + 0x100, 5),
        (POWER + 0x400, 5),
        (CLOCK, 18),
        (0x10000000, 13),
        (POWER + 0x500, 5),
    ]
    .into_iter()
    .enumerate()
    {
        write(MPU + 8, i as u32 + 2);
        write(MPU + 12, base as u32);
        write(MPU + 16, ((size - 1) << 1) | 1);
    }
}

pub fn handoff(stage: u32) {
    if selected() {
        #[cfg(feature = "rc-replay")]
        if crate::RADIO_MAIL != 0 {
            for (i, word) in test_mail().into_iter().enumerate() {
                assert_eq!(read(crate::RADIO_MAIL + 4 * i), word);
            }
        }
        assert_eq!(read(STAGE) + 1, stage);
        assert_eq!(read(PHASE), ClearHf as u32);
        #[cfg(feature = "rc-replay")]
        if stage == 1 {
            assert_eq!(read(RTC_STATE), 3);
            assert_eq!(read(INTEN), 1 << 16);
            assert_eq!(read(EVTEN), 1 << 16);
            assert_eq!(read(COMPARE), if read(STATE) >= 10 { 0x666 } else { 0xccd });
            write(MPU + 8, 2);
            write(MPU + 16, (11 << 1) | 1);
            write(MPU + 8, 0);
            unsafe { core::arch::asm!("dsb", "isb") };
        }
        write(STAGE, stage);
    }
}

#[unsafe(naked)]
unsafe extern "C" fn handler() {
    naked_asm!(
        "push.w {{r4-r11}}",
        "mov r0,sp",
        "push {{r1,lr}}",
        "bl {}",
        "pop {{r1,lr}}",
        "pop.w {{r4-r11}}",
        "bx lr",
        sym fault
    )
}

extern "C" fn fault(frame: usize) {
    assert_eq!(read(CFSR), 0x82);
    let addr = read(MMFAR) as usize;
    let pc = read(frame + 56) as usize;
    let op = unsafe { core::ptr::read_volatile(pc as *const u16) };
    let (load, reg, len) = if op & 0xf000 == 0x6000 || op & 0xf600 == 0x5000 {
        (op & 0x800 != 0, op & 7, 2)
    } else {
        let second = unsafe { core::ptr::read_volatile((pc + 2) as *const u16) };
        if op & 0xffe0 == 0xf840 {
            // Thumb word transfer with register offset and no base writeback.
            assert_eq!(second & 0x0fc0, 0);
        } else {
            assert_eq!(op & 0xffe0, 0xf8c0);
        }
        (op & 16 != 0, second >> 12, 4)
    };
    // r4..r11 precede the hardware frame (r0..r3, r12, lr, pc, xPSR).
    let slot = frame
        + 4 * match reg {
            0..=3 => reg + 8,
            4..=11 => reg - 4,
            12 => 12,
            14 => 13,
            _ => exit(200),
        } as usize;
    let value = if load { None } else { Some(read(slot)) };
    let result = access(pc, addr, value);
    if load {
        write(slot, result);
    }
    // A trapped Thumb instruction has not advanced its IT block yet.
    let psr = read(frame + 60);
    let it = ((psr >> 8) & 0xfc) | ((psr >> 25) & 3);
    if it != 0 {
        let next = if it & 7 == 0 {
            0
        } else {
            (it & 0xe0) | ((it << 1) & 31)
        };
        write(
            frame + 60,
            (psr & !0x0600fc00) | ((next & 0xfc) << 8) | ((next & 3) << 25),
        );
    }
    write(frame + 56, pc as u32 + len);
    write(CFSR, 0x82);
    write(HFSR, 1 << 30);
}

fn done(message: &'static [u8]) -> ! {
    unsafe {
        core::arch::asm!("bkpt 0xab",inout("r0")4u32=>_,in("r1")message.as_ptr());
    }
    exit(0)
}

fn advance(phase: Phase) {
    assert_eq!(read(PHASE), phase as u32);
    write(PHASE, phase as u32 + 1);
    write(POLLS, 0);
}

fn ready(pc: usize, phase: Phase, delay: u32, missing: bool) -> bool {
    assert_eq!(read(PHASE), phase as u32);
    let n = read(POLLS);
    if n == 0 {
        write(LAST_PC, pc as u32);
    } else {
        assert_eq!(read(LAST_PC), pc as u32);
    }
    write(POLLS, n + 1);
    if missing {
        if n + 1 == BUDGET {
            done(match phase {
                N2Running => b"stall N2 LFCLKSTAT\n\0",
                WaitHf => b"stall Embassy HFCLKSTARTED\n\0",
                WaitLf => b"stall Embassy LFCLKSTARTED\n\0",
                WaitRtc => b"stall Embassy RTC1\n\0",
                _ => exit(201),
            });
        }
        return false;
    }
    if read(CASE) == DELAYED && n < delay {
        return false;
    }
    advance(phase);
    true
}

fn legacy(pc: usize, addr: usize, v: Option<u32>) -> u32 {
    assert_eq!(read(STAGE), 0);
    let inherited = read(0x210400) != 0;
    match (addr - POWER, v) {
        (0x518, Some(1)) => {
            assert_eq!(pc, 0x78950);
            advance(N2Source);
            if inherited {
                advance(N2Start);
            }
        }
        (0x104, Some(0) | None) => assert_eq!(read(PHASE), N2Start as u32),
        (8, Some(1)) => {
            assert_eq!(pc, 0x7bac8);
            advance(N2Start);
        }
        (0x418, None) => {
            assert_eq!(pc, 0x7b978);
            if !ready(
                pc,
                N2Running,
                32,
                read(CASE) == NO_LF_STATUS || (cfg!(feature = "rc-replay") && read(CASE) == 56),
            ) {
                return 0;
            }
            let crystal = !inherited && (!cfg!(feature = "rc-replay") || read(CASE) == 26);
            write(POWER + 0x418, RUNNING | u32::from(crystal));
            write(POWER + 0x104, u32::from(read(CASE) != NO_PRIOR_LF_EVENT));
        }
        (0x510, _) => {}
        _ => exit(202),
    }
    if let Some(val) = v {
        write(addr, val);
    }
    read(addr)
}

#[cfg(feature = "rc-replay")]
const RTC_STATE: usize = STATE + 92;
#[cfg(feature = "rc-replay")]
const INTEN: usize = STATE + 96;
#[cfg(feature = "rc-replay")]
const EVTEN: usize = STATE + 100;
#[cfg(feature = "rc-replay")]
const COMPARE: usize = STATE + 104;

#[cfg(feature = "rc-replay")]
fn inherited(pc: usize, addr: usize, v: Option<u32>) -> Option<u32> {
    let stage = read(STAGE);
    if (0x220000..0x221000).contains(&addr) {
        if pc < 0x80000 {
            assert_eq!(stage, 0);
        }
        if let Some(x) = v {
            match addr - 0x220000 {
                0 | 4 | 8 => {
                    let step = read(RTC_STATE);
                    assert_eq!((pc, x), ([0x78758, 0x78760, 0x7c482][step as usize], 1));
                    write(RTC_STATE, step + 1);
                }
                0x304 => write(INTEN, read(INTEN) | x),
                0x308 => write(INTEN, read(INTEN) & !x),
                0x344 => write(EVTEN, read(EVTEN) | x),
                0x348 => write(EVTEN, read(EVTEN) & !x),
                0x540 => {
                    assert_eq!(pc, 0x7c49a);
                    write(COMPARE, x);
                }
                0x504 => assert!(pc >= 0x80000),
                0x508 => assert_eq!((pc, x), (0x7b698, 0)),
                _ => exit(206),
            }
            write(addr, x);
        }
        return Some(read(addr));
    }
    if stage != 0 && (POWER..POWER + 4096).contains(&addr) {
        assert_eq!((stage, addr), (1, POWER + 0x914));
        match v {
            None => assert_eq!((pc, read(addr)), (0x26004, 0x40)),
            Some(x) => {
                assert_eq!((pc, x), (0x2600a, 0x43));
                write(addr, x);
            }
        }
        return Some(read(addr));
    }
    if addr == POWER + 0x130 {
        assert!(matches!(pc, 0x77344 | 0x7b540) && v.is_none());
        return Some(read(addr));
    }
    None
}

fn access(pc: usize, addr: usize, v: Option<u32>) -> u32 {
    #[cfg(feature = "rc-replay")]
    if let Some(result) = inherited(pc, addr, v) {
        return result;
    }
    if (POWER..POWER + 0x1000).contains(&addr) {
        return legacy(pc, addr, v);
    }
    assert_eq!(read(STAGE), 2);
    assert!((APP..SIDATA).contains(&pc));
    if cfg!(feature = "bounded") {
        return bounded::access(addr, v);
    }
    let case = read(CASE);
    match (addr, v) {
        (0x10000404..=0x10000444, None) => return 0,
        (0x10001200 | 0x10001204 | 0x1000120c, None) => return u32::MAX,
        (0x4000c520..=0x4000c570, Some(0)) => {}
        (0x40000100, Some(0)) => {
            advance(ClearHf);
            assert_eq!(read(POWER + 0x518), 1);
            assert_ne!(read(POWER + 0x418) & RUNNING, 0);
            let stale = matches!(case, STALE_HF | FRESH_AFTER_STALE);
            assert_eq!(read(POWER + 0x100), stale as u32);
            assert_eq!(read(POWER + 0x40c) & RUNNING != 0, stale);
            write(POWER + 0x100, 0);
        }
        (0x40000000, Some(1)) => advance(StartHf),
        (0x40000100, None) => {
            if ready(pc, WaitHf, 64, matches!(case, NO_HF_EVENT | STALE_HF)) {
                write(POWER + 0x100, 1);
            }
            return read(POWER + 0x100);
        }
        (0x40000518, Some(0)) => {
            advance(SelectRc);
            write(POWER + 0x518, 0);
        }
        (0x40000104, Some(0)) => {
            advance(ClearLf);
            assert_eq!(read(POWER + 0x104), u32::from(case != NO_PRIOR_LF_EVENT));
            write(POWER + 0x104, 0);
        }
        (0x40000008, Some(1)) => advance(StartLf),
        (0x40000104, None) => {
            if ready(pc, WaitLf, 128, case == NO_LF_EVENT) {
                write(POWER + 0x104, 1);
            }
            return read(POWER + 0x104);
        }
        (0x4001154c, Some(0x800000)) | (0x40011304, Some(0x80002)) => {
            assert_eq!(read(PHASE), ClearRtc as u32)
        }
        (0x40011008, Some(1)) => advance(ClearRtc),
        (0x40011000, Some(1)) => advance(StartRtc),
        (0x40011504, None) => return u32::from(!ready(pc, WaitRtc, 16, case == RTC_BUSY)),
        (0x40000438, None) => {
            advance(UsbPower);
            done(b"reached USB power check\n\0");
        }
        _ => exit(203),
    }
    0
}
