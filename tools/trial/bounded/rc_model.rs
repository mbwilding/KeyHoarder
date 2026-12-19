use super::{POWER, RTC, RUNNING, STATE, count, read};

const STOP: usize = STATE + 60;
const SELECT: usize = STATE + 64;
const START: usize = STATE + 68;
const EVENTS: usize = STATE + 72;
const PRESCALER: usize = STATE + 76;
const STOP_POLLS: usize = STATE + 80;
const START_POLLS: usize = STATE + 84;
const PENDING_POLLS: usize = STATE + 88;

const ALREADY_RC: u32 = 27;
const SLOW: u32 = 28;
const STUCK_STOP: u32 = 29;
const NO_EVENT: u32 = 30;
const BAD_COPY: u32 = 31;
const LOST: u32 = 32;
const PENDING: u32 = 33;
const CHANGED_DIVIDER: u32 = 34;
pub(super) const LAST: u32 = 35;

pub(super) fn access(case: u32, addr: usize, v: Option<u32>) -> Option<u32> {
    let stopped = read(STOP) != 0;
    let started = read(START) != 0;
    let after_rtc = read(RTC) == 2;
    let rc = started || case == ALREADY_RC;
    let result = match (addr, v) {
        (0x40011508, None) => {
            count(PRESCALER);
            if case == SLOW || (after_rtc && case == CHANGED_DIVIDER) {
                45
            } else {
                read(0x220508)
            }
        }
        (0x40000308, Some(2)) => {
            assert_eq!(read(PRESCALER), 1);
            0
        }
        (0x40000414, None) => u32::from(!stopped || started),
        (0x40000418, None) => {
            if after_rtc && case == LOST {
                0
            } else if rc {
                RUNNING
            } else if stopped {
                let n = count(STOP_POLLS);
                if case == STUCK_STOP || (case == LAST && n < 255) {
                    RUNNING
                } else {
                    0
                }
            } else if case == PENDING && count(PENDING_POLLS) < 4 {
                0
            } else {
                read(POWER + 0x418)
            }
        }
        (0x4000041c, None) => u32::from(!rc || case == BAD_COPY),
        (0x40000518, None) => {
            if rc {
                0
            } else {
                read(POWER + 0x518)
            }
        }
        (0x40000104, Some(0)) => {
            assert_eq!(count(EVENTS), u32::from(stopped));
            0
        }
        (0x4000000c, Some(1)) => {
            assert!(!rc && !after_rtc);
            assert_eq!(read(EVENTS), 1);
            assert_eq!(count(STOP), 0);
            if case == PENDING {
                assert!(read(PENDING_POLLS) >= 5);
            }
            0
        }
        (0x40000518, Some(0)) => {
            assert!(stopped && read(STOP_POLLS) > 0 && case != STUCK_STOP);
            assert_eq!(count(SELECT), 0);
            0
        }
        (0x40000008, Some(1)) => {
            assert_eq!(read(SELECT), 1);
            assert_eq!(read(EVENTS), 2);
            assert_eq!(count(START), 0);
            0
        }
        (0x40000104, None) => {
            assert!(started);
            let n = count(START_POLLS);
            u32::from(case != NO_EVENT && n >= if case == LAST { 255 } else { 2 })
        }
        (0x40000438, None) => {
            assert!(after_rtc && rc);
            assert!(read(PRESCALER) >= 4);
            assert_eq!(read(STOP), u32::from(case != ALREADY_RC));
            return None;
        }
        _ => return None,
    };
    Some(result)
}
