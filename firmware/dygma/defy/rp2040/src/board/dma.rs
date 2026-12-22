use super::{DATA, Error, LED, Pins, Port, Registers, SPI, STATUS, TIMER};
use core::sync::atomic::{Ordering, fence};

pub(super) const TX: usize = 0x5000_0000;
pub(super) const RX: usize = TX + 0x40;
const INTR: usize = TX + 0x400;
const INTE0: usize = TX + 0x404;
const RX_DONE: u32 = 1 << 1;
const BUSY: u32 = 1 << 24;
const AHB_ERROR: u32 = 1 << 31;
const QUIET: u32 = 1 << 21;

impl<R: Registers> Port<R> {
    pub(super) fn begin_pwm(&mut self, pwm: &[u8; 198]) -> Result<u32, Error> {
        let mut frame = [0; 200];
        frame[..2].copy_from_slice(&[0x50, 1]);
        frame[2..].copy_from_slice(pwm);
        self.select(LED)?;
        let (source, sink) = self.regs.stage(&frame);
        self.regs.write(RX, DATA as u32);
        self.regs.write(RX + 4, sink);
        self.regs.write(RX + 8, 200);
        self.regs.write(TX, source);
        self.regs.write(TX + 4, DATA as u32);
        self.regs.write(TX + 8, 200);
        self.regs.write(SPI + 36, 3);
        let start = self.regs.read(TIMER);
        fence(Ordering::SeqCst);
        self.regs.write(INTR, RX_DONE);
        self.regs.write(INTE0, RX_DONE);
        self.regs.write(RX + 12, (17 << 15) | (1 << 11) | 1);
        self.regs.write(TX + 12, QUIET | (16 << 15) | (1 << 4) | 1);
        Ok(start)
    }

    pub(super) fn finish_pwm(&mut self, start: u32) -> Result<bool, Error> {
        let flags = self.regs.read(TX + 12) | self.regs.read(RX + 12);
        let done = flags & (BUSY | AHB_ERROR) == 0
            && self.regs.read(TX + 8) == 0
            && self.regs.read(RX + 8) == 0
            && self.regs.read(STATUS) & 16 == 0;
        if !done && flags & AHB_ERROR == 0 && self.regs.read(TIMER).wrapping_sub(start) < 2100 {
            return Ok(false);
        }
        self.regs.write(INTE0, 0);
        self.regs.write(INTR, RX_DONE);
        self.regs.write(SPI + 36, 0);
        self.set(LED, true);
        if !done {
            self.reset_bus()?;
            return Err(Error::Truncated);
        }
        fence(Ordering::SeqCst);
        Ok(true)
    }
}
