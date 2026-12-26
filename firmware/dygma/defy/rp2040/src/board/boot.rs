use super::{RESET, Registers, TIMER};

const CLK: usize = 0x4000_8000;
const SYS: usize = 0x4002_8000;
const USB: usize = 0x4002_c000;
const XOSC_STATUS: usize = 0x4002_4004;
const WD: usize = 0x4005_8000;
const WDSEL: usize = 0x4001_2008;
const REQUIRED: u32 = (1 << 21) | (1 << 13) | (1 << 8) | (1 << 5);
const LOADER_RESET: u32 = 0x01fb_eda3;
const DMA_AND_I2C: u32 = (1 << 2) | (1 << 3) | (1 << 4);
const ENABLE: u32 = 1 << 30;
const SCRATCH4: usize = WD + 0x1c;
const RETRY_AVAILABLE: u32 = u32::from_le_bytes(*b"DFY1");
const RETRY_SPENT: u32 = u32::from_le_bytes(*b"DFY0");
const RELOAD: u32 = 4_000_000;

#[derive(Debug, PartialEq)]
#[repr(u32)]
pub enum StartupError {
    Handoff = 1,
    Reference,
    PllReset,
    PllLock,
    System,
    Timer,
    Peripherals,
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    Board,
}

fn wait(regs: &impl Registers, address: usize, mask: u32, expected: u32) -> bool {
    (0..100_000).any(|_| regs.read(address) & mask == expected)
}

fn pll(regs: &mut impl Registers, base: usize, post: u32) -> Result<(), StartupError> {
    let bit = if base == SYS { 1 << 12 } else { 1 << 13 };
    regs.write(RESET + 0x2000, bit);
    regs.write(RESET + 0x3000, bit);
    if !wait(regs, RESET + 8, bit, bit) {
        return Err(StartupError::PllReset);
    }
    regs.write(base, 1);
    regs.write(base + 8, 100);
    regs.write(base + 4, 12);
    if !wait(regs, base, 1 << 31, 1 << 31) {
        return Err(StartupError::PllLock);
    }
    regs.write(base + 12, post);
    regs.write(base + 4, 4);
    Ok(())
}

#[derive(Debug, PartialEq)]
pub(super) enum Attempt {
    First,
    Retry,
}

pub(super) fn prepare(regs: &mut impl Registers) -> Result<Attempt, StartupError> {
    let attempt = match regs.read(WD + 8) & 3 {
        0 | 2 => Attempt::First,
        1 if regs.read(SCRATCH4) == RETRY_AVAILABLE => Attempt::Retry,
        _ => return Err(StartupError::Handoff),
    };
    let reset = regs.read(RESET) & 0x01ff_ffff;
    // The loader sets bits. We reset DMA ourselves and leave I2C alone.
    let held = reset & !DMA_AND_I2C == LOADER_RESET;
    if regs.read(WD) & ENABLE != 0
        || (!held && (reset & REQUIRED != 0 || regs.read(RESET + 8) & REQUIRED != REQUIRED))
        || regs.read(XOSC_STATUS) & (1 << 31) == 0
        || regs.read(CLK + 0x30) & 3 != 2
        || regs.read(CLK + 0x34) != 0x100
        || regs.read(CLK + 0x38) != 4
        || (!held
            && (regs.read(USB) & 0x8000013f != 0x80000001
                || regs.read(USB + 4) & 0x29 != 0
                || regs.read(USB + 8) != 100
                || regs.read(USB + 12) != 0x55000))
    {
        return Err(StartupError::Handoff);
    }
    regs.write(CLK + 0x78, 0);
    regs.write(CLK + 0x303c, 1);
    if !wait(regs, CLK + 0x44, !0, 1) {
        return Err(StartupError::Reference);
    }
    regs.write(CLK + 0x40, 0x100);
    regs.write(CLK + 0x3048, 1 << 11);
    if held {
        pll(regs, USB, 0x55000)?;
    }
    pll(regs, SYS, 0x54000)?;
    regs.write(CLK + 0x3c, 0);
    regs.write(CLK + 0x3c, 1);
    if !wait(regs, CLK + 0x44, !0, 2) {
        return Err(StartupError::System);
    }
    regs.write(CLK + 0x48, 2 << 5);
    regs.write(CLK + 0x48, (1 << 11) | (2 << 5));
    regs.write(WD + 0x2c, (1 << 9) | 12);
    if held {
        regs.write(RESET + 0x3000, REQUIRED);
        if !wait(regs, RESET + 8, REQUIRED, REQUIRED) {
            return Err(StartupError::Peripherals);
        }
    }
    let first = regs.read(TIMER);
    if !wait(regs, WD + 0x2c, 0x7ff, 0x60c) || !(0..100_000).any(|_| regs.read(TIMER) != first) {
        return Err(StartupError::Timer);
    }
    Ok(attempt)
}

pub(super) fn arm(regs: &mut impl Registers, attempt: Attempt) {
    let marker = match attempt {
        Attempt::First => RETRY_AVAILABLE,
        Attempt::Retry => RETRY_SPENT,
    };
    regs.write(WDSEL, 0x1fffc);
    regs.write(SCRATCH4, marker);
    regs.write(WD + 4, RELOAD);
    regs.write(WD, ENABLE | (7 << 24));
}

pub(super) struct Schedule {
    last: u32,
    ms: u32,
    fed: u32,
}

impl Schedule {
    const FEED_MS: u32 = 100;
    /// Running this long earns another watchdog retry. A crash at startup still stops.
    #[cfg(any(test, feature = "dock-budget"))]
    const STABLE_MS: u32 = 10_000;

    pub(super) fn new(now: u32) -> Self {
        Self {
            last: now.wrapping_sub(1000),
            ms: u32::MAX,
            fed: 0,
        }
    }
    pub(super) fn scan_due(&mut self, regs: &impl Registers) -> Option<u32> {
        let us = regs.read(TIMER).wrapping_sub(self.last);
        if us < 1000 {
            return None;
        }
        let ticks = us / 1000;
        self.ms = self.ms.wrapping_add(ticks);
        self.last = self.last.wrapping_add(ticks * 1000);
        Some(self.ms)
    }

    pub(super) fn deadline(&self, interval_us: u32) -> u32 {
        self.last.wrapping_add(interval_us)
    }

    pub(super) fn now_ms(&self) -> u32 {
        self.ms
    }

    pub(super) fn feed(&mut self, regs: &mut impl Registers) {
        if self.ms.wrapping_sub(self.fed) >= Self::FEED_MS {
            self.fed = self.ms;
            regs.write(WD + 4, RELOAD);
            #[cfg(any(test, feature = "dock-budget"))]
            if self.ms >= Self::STABLE_MS {
                regs.write(SCRATCH4, RETRY_AVAILABLE);
            }
        }
    }

    #[cfg(any(test, feature = "shared-spi"))]
    pub(super) fn watchdog_in_ms(&self) -> u32 {
        Self::FEED_MS.saturating_sub(self.ms.wrapping_sub(self.fed))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{cell::Cell, vec::Vec};

    #[derive(Default)]
    struct Model {
        writes: Vec<(usize, u32)>,
        fault: Option<StartupError>,
        override_reg: Option<(usize, u32)>,
        scratch: u32,
        us: Cell<u32>,
    }

    impl Registers for Model {
        fn stage(&mut self, _: &[u8; 200]) -> (u32, u32) {
            unreachable!()
        }
        fn stage_strip(&mut self, _: &[u32; 53]) -> u32 {
            unreachable!()
        }

        fn read(&self, addr: usize) -> u32 {
            if let Some((reg, value)) = self.override_reg
                && addr == reg
            {
                return value;
            }
            let fail = self.fault.as_ref();
            match addr {
                RESET => 0,
                SCRATCH4 => self.scratch,
                WD => {
                    if fail == Some(&StartupError::Handoff) {
                        ENABLE
                    } else {
                        0
                    }
                }
                a if a == WD + 8 => 0,
                XOSC_STATUS => 1 << 31,
                USB => 0x80000001,
                SYS => {
                    if fail == Some(&StartupError::PllLock) {
                        0
                    } else {
                        1 << 31
                    }
                }
                TIMER => {
                    let t = self.us.get();
                    if fail != Some(&StartupError::Timer) {
                        self.us.set(t.wrapping_add(1));
                    }
                    t
                }
                a if a == RESET + 8 => {
                    if fail == Some(&StartupError::PllReset) {
                        REQUIRED
                    } else {
                        REQUIRED | 1 << 12
                    }
                }
                a if a == CLK + 0x30 => 2,
                a if a == CLK + 0x34 => 256,
                a if a == CLK + 0x38 => 4,
                a if a == CLK + 0x44 => {
                    if self.writes.contains(&(CLK + 0x3c, 1)) {
                        if fail == Some(&StartupError::System) {
                            1
                        } else {
                            2
                        }
                    } else if fail == Some(&StartupError::Reference) {
                        2
                    } else {
                        1
                    }
                }
                a if a == USB + 4 => 4,
                a if a == USB + 8 => 100,
                a if a == USB + 12 => 0x55000,
                a if a == WD + 0x2c => 0x60c,
                _ => panic!("unexpected read {addr:x}"),
            }
        }

        fn write(&mut self, addr: usize, value: u32) {
            if addr == SCRATCH4 {
                self.scratch = value;
            }
            self.writes.push((addr, value));
        }
    }

    #[test]
    fn invalid_handoffs_do_not_touch_registers() {
        for invalid in [
            (WD + 8, 1),
            (RESET + 8, 0),
            (RESET, LOADER_RESET ^ 1),
            (XOSC_STATUS, 0),
            (CLK + 0x30, 0),
            (CLK + 0x34, 512),
            (CLK + 0x38, 1),
            (USB, 1),
            (USB, 0x80000101),
            (USB + 4, 8),
            (USB + 8, 125),
            (USB + 12, 0x54000),
        ] {
            let mut regs = Model {
                override_reg: Some(invalid),
                ..Default::default()
            };
            assert_eq!(prepare(&mut regs), Err(StartupError::Handoff));
            assert!(regs.writes.is_empty());
        }
    }

    #[test]
    fn published_loader_reset_restarts_usb_pll_before_releasing_io() {
        let mut regs = Model {
            override_reg: Some((RESET, LOADER_RESET)),
            ..Default::default()
        };
        prepare(&mut regs).unwrap();
        let position = |write| regs.writes.iter().position(|&w| w == write).unwrap();
        assert!(position((USB + 12, 0x55000)) < position((RESET + 0x3000, REQUIRED)));
    }

    #[test]
    fn loader_set_alias_preserves_prior_resets() {
        for extra in 0..8 {
            let mask = LOADER_RESET | (extra << 2);
            let mut regs = Model {
                override_reg: Some((RESET, mask)),
                ..Default::default()
            };
            assert_eq!(prepare(&mut regs), Ok(Attempt::First));
            assert!(
                !regs
                    .writes
                    .iter()
                    .any(|&(addr, value)| { addr == RESET + 0x3000 && value & DMA_AND_I2C != 0 })
            );
            for bit in [6, 9, 12, 18] {
                let mut regs = Model {
                    override_reg: Some((RESET, mask | (1 << bit))),
                    ..Default::default()
                };
                assert_eq!(prepare(&mut regs), Err(StartupError::Handoff));
                assert!(regs.writes.is_empty());
            }
        }
    }

    #[test]
    fn timer_reset_allows_one_owned_retry() {
        let mut regs = Model::default();
        for (reason, expected, marker) in [
            (0, Attempt::First, RETRY_AVAILABLE),
            (1, Attempt::Retry, RETRY_SPENT),
        ] {
            regs.override_reg = Some((WD + 8, reason));
            regs.writes.clear();
            let attempt = prepare(&mut regs).unwrap();
            assert_eq!(attempt, expected);
            arm(&mut regs, attempt);
            assert_eq!(regs.scratch, marker);
        }
        regs.writes.clear();
        for (reason, marker) in [(1, RETRY_SPENT), (1, 0x6ab73121), (3, RETRY_AVAILABLE)] {
            regs.scratch = marker;
            regs.override_reg = Some((WD + 8, reason));
            assert_eq!(prepare(&mut regs), Err(StartupError::Handoff));
            assert!(regs.writes.is_empty());
        }
    }

    #[test]
    fn a_stable_run_renews_the_retry_but_a_startup_crash_does_not() {
        for start in [0, u32::MAX - 512] {
            for (ran_ms, next) in [
                (9_900, Err(StartupError::Handoff)),
                (10_100, Ok(Attempt::Retry)),
            ] {
                let mut regs = Model {
                    scratch: RETRY_AVAILABLE,
                    override_reg: Some((WD + 8, 1)),
                    ..Default::default()
                };
                let attempt = prepare(&mut regs).unwrap();
                arm(&mut regs, attempt);
                assert_eq!(regs.scratch, RETRY_SPENT);
                let mut clock = Schedule::new(start);
                for ms in 0..ran_ms {
                    regs.us.set(start.wrapping_add(ms * 1000));
                    clock.scan_due(&regs);
                    clock.feed(&mut regs);
                }
                regs.writes.clear();
                assert_eq!(prepare(&mut regs), next);
            }
        }
    }

    #[test]
    fn clocks_then_watchdog() {
        let mut regs = Model::default();
        let attempt = prepare(&mut regs).unwrap();
        assert!(regs.writes.windows(7).any(|w| w
            == [
                (SYS, 1),
                (SYS + 8, 100),
                (SYS + 4, 12),
                (SYS + 12, 0x54000),
                (SYS + 4, 4),
                (CLK + 0x3c, 0),
                (CLK + 0x3c, 1)
            ]));
        assert!(
            regs.writes
                .ends_with(&[(CLK + 0x48, 64), (CLK + 0x48, 0x840), (WD + 0x2c, 524)])
        );
        arm(&mut regs, attempt);
        assert!(regs.writes.ends_with(&[
            (WDSEL, 0x1fffc),
            (SCRATCH4, RETRY_AVAILABLE),
            (WD + 4, 4_000_000),
            (WD, 0x47000000)
        ]));
    }

    #[test]
    fn startup_stops_before_enabling_outputs_on_failure() {
        use StartupError::*;
        for fault in [Handoff, Reference, PllReset, PllLock, System, Timer] {
            let mut regs = Model {
                fault: Some(fault),
                ..Default::default()
            };
            assert_eq!(prepare(&mut regs).err(), regs.fault);
            if regs.fault == Some(Handoff) {
                assert!(regs.writes.is_empty());
            }
            assert!(
                !regs
                    .writes
                    .iter()
                    .any(|&(addr, _)| addr == WD || addr == WDSEL || addr >= super::super::SIO)
            );
        }
    }

    #[test]
    fn timer_wrap_and_missed_ticks_keep_phase_and_watchdog_deadlines() {
        let mut regs = Model::default();
        let start = u32::MAX - 512;
        let mut clock = Schedule::new(start);
        for (elapsed, expected) in [
            (0, Some(0)),
            (999, None),
            (1000, Some(1)),
            (101500, Some(101)),
            (101999, None),
            (102000, Some(102)),
        ] {
            regs.us.set(start.wrapping_add(elapsed));
            assert_eq!(clock.scan_due(&regs), expected);
            clock.feed(&mut regs);
        }
        assert_eq!(regs.writes, [(WD + 4, 4_000_000)]);
    }
}
