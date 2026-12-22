use super::{POWER, RTC, RUNNING, STATE, count, read, write};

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
const LAST_POLL: u32 = 35;
const OTHER_RTC_USER: u32 = 36;
const STOP_IGNORED: u32 = 37;
const IRQ_STUCK: u32 = 38;
const STALE_COMPARE: u32 = 39;
const BUSY_FIRST: u32 = 40;
const BUSY_LAST: u32 = 48;
const LATE_PPI: u32 = 49;
const LATE_RTC: u32 = 50;
pub(super) const LAST: u32 = 56;
const OWNER_READS: usize = STATE + 112;

fn ownership(case: u32, addr: usize) -> Option<u32> {
    let fields = [
        0x40000304, 0x4001f500, 0x40001550, 0x4000b304, 0x4000b340, 0x4000b504, 0x40024304,
        0x40024340, 0x40024504,
    ];
    let index = fields.iter().position(|&x| x == addr)? as u32;
    let n = count(OWNER_READS);
    assert!(n < 18);
    assert_eq!(n % 9, index);
    assert_eq!(read(CLEANUP), if n < 9 { 0 } else { 11 });
    Some(
        if (case <= BUSY_LAST && case == BUSY_FIRST + n)
            || (case == LATE_PPI && n == 10)
            || (case == LATE_RTC && n == 17)
        {
            if index == 0 { 1 << 3 } else { 1 }
        } else {
            0
        },
    )
}
const CLEANUP: usize = STATE + 108;

pub(super) fn check_refusal(case: u32) {
    let expected = match case {
        SLOW | BUSY_FIRST..=BUSY_LAST => 0,
        OTHER_RTC_USER => 2,
        STOP_IGNORED => 7,
        IRQ_STUCK => 9,
        STALE_COMPARE | LATE_PPI | LATE_RTC => 11,
        _ => unreachable!(),
    };
    assert_eq!(read(CLEANUP), expected);
    assert_eq!(read(STOP), 0);
}

fn rtc_takeover(case: u32, addr: usize, v: Option<u32>) -> Option<u32> {
    use super::super::{EVTEN, INTEN, RTC_STATE};
    let step = read(CLEANUP);
    if step >= 10 {
        return None;
    }
    let (reg, expected) = [
        (0x304, None),
        (0x340, None),
        (0x308, Some(1 << 16)),
        (0x348, Some(1 << 16)),
        (4, Some(1)),
        (0x504, None),
        (0x504, None),
        (0x140, Some(0)),
        (0x304, None),
        (0x340, None),
    ][step as usize];
    assert_eq!((addr, v), (0x40011000 + reg, expected));
    count(CLEANUP);
    Some(match step {
        0 => {
            assert_eq!(read(0xe000e100) & (1 << 17), 0);
            write(0xe000e200, 1 << 17);
            assert_ne!(read(0xe000e200) & (1 << 17), 0);
            read(INTEN) | if case == OTHER_RTC_USER { 1 << 17 } else { 0 }
        }
        1 | 9 => read(EVTEN),
        2 => {
            if case != IRQ_STUCK {
                write(INTEN, 0);
            }
            0
        }
        3 => {
            write(EVTEN, 0);
            0
        }
        4 => {
            assert_eq!(read(RTC_STATE), 3);
            0
        }
        5 | 6 => read(0x220504) + u32::from(step == 6 && case == STOP_IGNORED),
        7 => 0,
        8 => {
            assert_eq!(read(0xe000e200) & (1 << 17), 0);
            read(INTEN)
        }
        _ => unreachable!(),
    })
}

pub(super) fn access(case: u32, addr: usize, v: Option<u32>) -> Option<u32> {
    if v.is_none()
        && let Some(result) = ownership(case, addr)
    {
        return Some(result);
    }
    let stopped = read(STOP) != 0;
    let started = read(START) != 0;
    let after_rtc = read(RTC) == 2;
    let rc = started || case == ALREADY_RC;
    if (0x40011000..0x40012000).contains(&addr)
        && read(PRESCALER) == 1
        && let Some(result) = rtc_takeover(case, addr, v)
    {
        return Some(result);
    }
    let result = match (addr, v) {
        (0x40011508, None) => {
            count(PRESCALER);
            if case == SLOW || (after_rtc && case == CHANGED_DIVIDER) {
                45
            } else {
                read(0x220508)
            }
        }
        (0x40011140, None) => {
            assert_eq!(count(CLEANUP), 10);
            u32::from(case == STALE_COMPARE)
        }
        (0x40000308, Some(2)) => {
            assert_eq!(read(CLEANUP), 11);
            assert_eq!(read(OWNER_READS), 18);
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
                if case == STUCK_STOP || (case == LAST_POLL && n < 255) {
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
            u32::from(case != NO_EVENT && n >= if case == LAST_POLL { 255 } else { 2 })
        }
        (0x40000438, None) => {
            if crate::RADIO_MAIL != 0 {
                for (i, word) in super::super::test_mail().into_iter().enumerate() {
                    assert_eq!(
                        read(crate::RADIO_MAIL + 4 * i),
                        if i == 0 { 0 } else { word }
                    );
                }
            }
            assert!(after_rtc && rc);
            assert!(read(PRESCALER) >= 4);
            assert_eq!(read(STOP), u32::from(case != ALREADY_RC));
            return None;
        }
        _ => return None,
    };
    Some(result)
}
