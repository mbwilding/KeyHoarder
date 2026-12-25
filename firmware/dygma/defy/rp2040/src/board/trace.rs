//! Record of the last run without a cable, sent as battery levels once the cable returns.
use super::{Error, Registers};
use crate::{Half, radio::Radio};

// Scratch 0 and 1. The published loader and boot ROM leave them alone.
// They survive a watchdog reset but not a power loss.
const RECORD: usize = 0x4005_800c;
const TIME: usize = 0x4005_8010;
const MAGIC: u32 = 0x5d << 24;

/// See docs/defy-handover.md for reading the levels.
pub(super) struct Trace {
    /// Magic, retries left, first fault, restarts, driver error, progress and pipe state.
    record: u32,
    /// Frame at the first fault, then quarter seconds without a cable.
    time: u32,
    since: u32,
    wired: bool,
    shown: u32,
    /// Sent instead of the run without a cable once the half has been docked.
    pub(super) docked: Option<(u32, u32)>,
}

impl Trace {
    pub(super) const STEP: u32 = 12;
    pub(super) const VALUES: u32 = 16;

    #[inline(never)]
    pub(super) fn new(regs: &mut impl Registers) -> Self {
        let mut trace = Self {
            record: regs.read(RECORD),
            time: regs.read(TIME),
            since: 0,
            wired: false,
            shown: 0,
            docked: None,
        };
        if trace.record >> 24 != MAGIC >> 24 {
            trace.record = MAGIC;
            trace.time = 0;
        } else if trace.record >> 12 & 15 != 15 {
            trace.record += 1 << 12;
        }
        trace.store(regs);
        trace
    }

    fn store(&self, regs: &mut impl Registers) {
        regs.write(TIME, self.time);
        regs.write(RECORD, self.record);
    }

    #[inline(never)]
    pub(super) fn fail(&mut self, regs: &mut impl Registers, error: Error) {
        self.record = self.record & !0xf00 | (error as u32 + 1) << 8;
        self.store(regs);
    }

    #[inline(never)]
    pub(super) fn update(&mut self, regs: &mut impl Registers, now: u32, radio: &mut Radio<'_>) {
        let start = self.wired != radio.parked;
        self.wired = radio.parked;
        if self.wired {
            let half = radio.cable();
            if start || !half.online() && self.shown == 0 {
                self.shown = 0;
                self.since = now;
            }
            self.send(now, half);
            return;
        }
        if start {
            self.record &= 0xff00_f000;
            self.time = 0;
            self.since = now;
            radio.first_fault = 0;
        }
        self.record = self.record & !0x00f0_000f | radio.progress();
        if self.record & 0xf_0000 == 0 {
            self.record |= radio.first_fault & 0xf_0000;
            self.time |= radio.first_fault << 16;
        }
        if now.wrapping_sub(self.since) >= 256 && self.time & 0xffff != 0xffff {
            self.since = self.since.wrapping_add(256);
            self.time += 1;
        }
        self.store(regs);
    }

    fn send(&mut self, now: u32, half: &mut Half) {
        let step = now.wrapping_sub(self.since) >> Self::STEP;
        if self.shown > Self::VALUES || !half.online() {
            return;
        }
        if step >= Self::VALUES {
            self.shown = Self::VALUES + 1;
            self.docked = None;
            half.pending_level = half.monitor.level();
            half.pending_status = half.monitor.status();
            return;
        }
        let (record, time) = self.docked.unwrap_or((self.record, self.time));
        let word = if step < 8 { record } else { time };
        let level = (word >> (4 * (7 - (step & 7))) & 15) as u8 + 50 * (step as u8 & 1);
        if self.shown != step + 1 {
            self.shown = step + 1;
            half.pending_level = Some(level);
        }
        half.pending_level.take_if(|n| *n != level);
        half.pending_status = None;
    }
}
