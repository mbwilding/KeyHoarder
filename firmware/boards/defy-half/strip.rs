use super::{Error, Pins, Port, RESET, Registers, TIMER, dma};
use crate::Lights;
use core::sync::atomic::{Ordering, fence};

pub(super) const PIO: usize = 0x5020_0000;
pub(super) const CHANNEL: usize = dma::TX + 0x80;
const PIN: u8 = 13;
const POWER: u8 = 14;
const SM: usize = PIO + 0xc8;
const EMPTY: u32 = 1 << 24;
const PROGRAM: [u32; 4] = [
    0x6000 | 0x1000 | (2 << 8) | 0x21, // OUT X, 1 side 1 [2]
    (1 << 8) | 0x23,                   // JMP !X, 3 side 0 [1]
    4 << 8,                            // JMP 0 side 0 [4]
    0xa042 | 0x1000 | (4 << 8),        // NOP side 1 [4]
];

enum State {
    PowerUp(u32),
    Ready,
    Sending(u32),
    Latching(u32),
}

pub(super) struct Strip {
    state: State,
    limit: u8,
    dirty: bool,
    last: Option<[u32; 53]>,
}

impl<R: Registers> Port<R> {
    pub(super) fn enable_strip(&mut self, limit: u8) -> Result<(), Error> {
        self.output(POWER, false);
        self.regs.write(RESET + 0x2000, 1 << 10);
        self.regs.write(RESET + 0x3000, 1 << 10);
        for _ in 0..1024 {
            if self.regs.read(RESET + 8) & (1 << 10) != 0 {
                for (i, word) in PROGRAM.into_iter().enumerate() {
                    self.regs.write(PIO + 0x48 + i * 4, word);
                }
                self.regs.write(SM, (7 << 16) | (128 << 8));
                self.regs.write(SM + 4, 3 << 12);
                self.regs.write(SM + 8, (1 << 30) | (1 << 17));
                self.regs.write(SM + 20, (1 << 26) | (u32::from(PIN) << 5));
                self.regs.write(SM + 16, 0xe001);
                self.regs.write(SM + 16, 0xe081);
                self.regs.write(SM + 16, 0);
                self.regs.write(SM + 20, (1 << 29) | (u32::from(PIN) << 10));
                self.regs.write(PIO, 0x110);
                self.regs.write(PIO, 1);
                self.function(PIN, 6);
                self.set(POWER, true);
                self.strip = Some(Strip {
                    state: State::PowerUp(self.regs.read(TIMER)),
                    limit,
                    dirty: true,
                    last: None,
                });
                return Ok(());
            }
        }
        Err(Error::Truncated)
    }

    pub(super) fn disable_strip(&mut self) {
        if self.strip.take().is_some() {
            self.set(POWER, false);
            self.regs.write(PIO, 0);
        }
    }

    pub(super) fn poll_strip(&mut self, lights: &Lights) -> Result<bool, Error> {
        let Some(strip) = &mut self.strip else {
            return Ok(true);
        };
        if self.shift.is_some() {
            return Ok(false);
        }
        let result = strip.poll(&mut self.regs, lights);
        if result.is_err() {
            self.disable_strip();
        }
        result
    }
}

impl Strip {
    #[cfg(any(test, feature = "shared-spi"))]
    pub(super) fn cancel_refresh(&mut self) {
        self.dirty = false;
    }

    pub(super) fn refresh(&mut self) {
        self.dirty = true;
    }

    fn poll(&mut self, regs: &mut impl Registers, lights: &Lights) -> Result<bool, Error> {
        let now = regs.read(TIMER);
        match self.state {
            State::PowerUp(start) if now.wrapping_sub(start) < 1000 => return Ok(false),
            State::Latching(start) if now.wrapping_sub(start) < 350 => return Ok(false),
            State::Sending(start) => {
                let ctrl = regs.read(CHANNEL + 12);
                if ctrl & (1 << 31) != 0 {
                    return Err(Error::Truncated);
                }
                if ctrl & (1 << 24) == 0
                    && regs.read(CHANNEL + 8) == 0
                    && regs.read(PIO + 4) & EMPTY != 0
                {
                    fence(Ordering::SeqCst);
                    self.state = State::Latching(now);
                } else if now.wrapping_sub(start) >= 4000 {
                    return Err(Error::Truncated);
                }
                return Ok(false);
            }
            _ => self.state = State::Ready,
        }
        if !self.dirty {
            return Ok(true);
        }
        self.dirty = false;
        let frame = lights.strip_buffer(self.limit);
        if self.last.as_ref() == Some(&frame) {
            return Ok(true);
        }
        let address = regs.stage_strip(&frame);
        regs.write(CHANNEL, address);
        regs.write(CHANNEL + 4, (PIO + 0x10) as u32);
        regs.write(CHANNEL + 8, 53);
        fence(Ordering::SeqCst);
        regs.write(
            CHANNEL + 12,
            (1 << 21) | (2 << 11) | (1 << 4) | (2 << 2) | 1,
        );
        self.last = Some(frame);
        self.state = State::Sending(now);
        Ok(false)
    }
}
