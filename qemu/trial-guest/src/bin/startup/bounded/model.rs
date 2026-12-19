use super::{CASE, DELAYED, POWER, RTC_BUSY, RUNNING, STATE, done, exit, read, write};

const COLD_LF: u32 = 10;
const PENDING_LF: u32 = 11;
const MISSING_LF: u32 = 12;
const PENDING_HF: u32 = 13;
const HF_RC_ONLY: u32 = 14;
const SYNTH: u32 = 15;
const LOST_HF: u32 = 16;
const FROZEN_RTC: u32 = 17;
const INHERITED_RC: u32 = 18;
const LAST_POLL: u32 = 19;
const LATE_HF: u32 = 20;
const LOST_LF: u32 = 21;
const LATE_LF: u32 = 22;
const LATE_CLEAR: u32 = 23;
const LATE_TICK: u32 = 24;
#[cfg(feature = "rc-replay")]
#[path = "rc_model.rs"]
mod rc_model;
#[cfg(feature = "rc-replay")]
pub const LAST_CASE: u32 = rc_model::LAST;
#[cfg(not(feature = "rc-replay"))]
pub const LAST_CASE: u32 = LATE_TICK;

const CHECKED: usize = STATE + 24;
const LF_READS: usize = STATE + 28;
const HF_READS: usize = STATE + 32;
const RTC_READS: usize = STATE + 36;
const LF_START: usize = STATE + 40;
const HF_START: usize = STATE + 44;
const RTC: usize = STATE + 48;
const LF_SOURCE: usize = STATE + 52;

const MASKED: usize = STATE + 56;

#[cfg(feature = "bounded")]
pub fn install() {
    let at = crate::NEURON_CLOCK_FAULT & !1;
    let delta = ((observe as *const () as usize) & !1)
        .checked_sub(at + 4)
        .unwrap();
    assert!(delta < 1 << 22);
    let jump = 0xb800f000 | (delta >> 12) | (((delta >> 1) & 0x7ff) << 16);
    crate::rf::replace(at, 0xe7fdbf20, jump as u32);
}

#[cfg(feature = "bounded")]
extern "C" fn observe(reason: u32) -> ! {
    assert_eq!(read(CHECKED), 1);
    assert_eq!(read(MASKED), u32::from(reason != 1));
    match reason {
        #[cfg(feature = "rc-replay")]
        2 => rc_model::check_refusal(read(CASE)),
        3 if !cfg!(feature = "rc-replay") => assert_eq!(read(LF_READS), 257),
        4 => assert_eq!(read(HF_READS), 257),
        6 => assert_eq!(read(RTC_READS), 256),
        7 => assert_eq!(read(RTC_READS), 257),
        _ => (),
    }
    done(match reason {
        1 => b"blocked watchdog\n\0",
        2 => b"blocked LF source\n\0",
        3 => b"timeout LF\n\0",
        4 => b"timeout HF\n\0",
        5 => b"lost clock\n\0",
        6 => b"timeout RTC clear\n\0",
        7 => b"timeout RTC progress\n\0",
        _ => exit(205),
    })
}

fn count(at: usize) -> u32 {
    let n = read(at);
    assert!(n < 513);
    write(at, n + 1);
    n
}

fn lf(case: u32) -> u32 {
    let n = count(LF_READS);
    match case {
        SYNTH => RUNNING | 2,
        INHERITED_RC => RUNNING,
        LOST_LF if read(RTC) == 2 => 0,
        COLD_LF | LAST_POLL | LATE_LF if n == 0 => 0,
        COLD_LF | LAST_POLL | LATE_LF => {
            assert_eq!(read(LF_START), 1);
            let ready = match case {
                COLD_LF => 1,
                LAST_POLL => 256,
                _ => 257,
            };
            if n < ready { 0 } else { RUNNING }
        }
        PENDING_LF if n < 32 => 0,
        MISSING_LF => 0,
        _ => read(POWER + 0x418),
    }
}

fn hf(case: u32) -> u32 {
    let n = count(HF_READS);
    let xtal = RUNNING | 1;
    if read(POWER + 0x40c) == xtal {
        return xtal;
    }
    if n == 0 {
        return RUNNING;
    }
    assert_eq!(read(HF_START), u32::from(case != PENDING_HF));
    match case {
        HF_RC_ONLY => RUNNING,
        LOST_HF if read(RTC) == 2 => RUNNING,
        DELAYED | PENDING_HF if n < 65 => RUNNING,
        LAST_POLL if n < 256 => RUNNING,
        LATE_HF if n < 257 => RUNNING,
        _ => xtal,
    }
}

fn counter(case: u32) -> u32 {
    assert_eq!(read(RTC), 2);
    let n = count(RTC_READS);
    match case {
        RTC_BUSY => 1,
        FROZEN_RTC => 0,
        DELAYED if n < 16 => 1,
        DELAYED if n < 32 => 0,
        LATE_CLEAR if n < 256 => 1,
        LATE_TICK if n < 257 => 0,
        LAST_POLL if n < 255 => 1,
        LAST_POLL if n < 511 => 0,
        _ => u32::from(n != 0),
    }
}

pub fn access(addr: usize, v: Option<u32>) -> u32 {
    let case = read(CASE);
    if addr == 0x40010400 {
        assert_eq!(v, None);
        assert_eq!(count(CHECKED), 0);
        return read(0x210400);
    }
    assert_eq!(read(CHECKED), 1);
    assert_eq!(read(0x210400), 0);
    if (addr, v) == (0x40000308, Some(3)) {
        assert_eq!(count(MASKED), 0);
        return 0;
    }
    assert_eq!(read(MASKED), 1);
    #[cfg(feature = "rc-replay")]
    if let Some(value) = rc_model::access(case, addr, v) {
        return value;
    }
    #[cfg(feature = "rc-replay")]
    let case = match case {
        51 => HF_RC_ONLY,
        52 => LOST_HF,
        53 => RTC_BUSY,
        54 => FROZEN_RTC,
        55 => LAST_POLL,
        _ => case,
    };
    match (addr, v) {
        (0x40000418, None) => return lf(case),
        (0x40000414, None) => return u32::from(matches!(case, PENDING_LF | MISSING_LF)),
        (0x40000518, Some(0)) => {
            assert!(matches!(case, COLD_LF | LAST_POLL | LATE_LF));
            assert_eq!(count(LF_SOURCE), 0);
        }
        (0x40000008, Some(1)) => {
            assert_eq!(read(LF_SOURCE), 1);
            assert_eq!(count(LF_START), 0);
        }
        (0x4000040c, None) => return hf(case),
        (0x40000408, None) => return u32::from(case == PENDING_HF),
        (0x40000000, Some(1)) => {
            assert_ne!(case, PENDING_HF);
            assert_eq!(read(POWER + 0x40c), 0);
            assert_eq!(count(HF_START), 0);
        }
        (0x10000404..=0x10000444, None) => return 0,
        (0x10001200 | 0x10001204 | 0x1000120c, None) => return u32::MAX,
        (0x4000c520..=0x4000c570, Some(0)) => assert!(read(HF_READS) >= 2),
        (0x4001154c, Some(0x800000)) | (0x40011304, Some(0x80002)) => assert_eq!(read(RTC), 0),
        (0x40011008, Some(1)) => assert_eq!(count(RTC), 0),
        (0x40011000, Some(1)) => assert_eq!(count(RTC), 1),
        (0x40011504, None) => return counter(case),
        (0x40000438, None) => {
            assert_eq!(
                read(RTC_READS),
                match case {
                    LAST_POLL => 512,
                    DELAYED => 33,
                    _ => 2,
                }
            );
            done(b"reached USB power check\n\0");
        }
        _ => exit(204),
    }
    0
}
