use super::{Error, IO, Pins, Port, RADIO_CS, Registers};
use crate::coprocessor::{
    Frame, MAX_FRAME,
    spi::{Link, Transfer},
};
use crate::radio::{Pipe, Radio, RadioStartup};

const INTR3: usize = IO + 0xfc;
const PROC0_INTE3: usize = IO + 0x10c;
const READY_RISE: u32 = 1 << 3;
const READY_HIGH: u32 = 1 << 1;

impl<R, H> super::Driver<R, H> {
    #[cfg(test)]
    pub(super) fn switch<T>(self, change: impl FnOnce(H) -> T) -> super::Driver<R, T> {
        self.try_switch(|half| Ok(change(half))).unwrap()
    }

    pub(super) fn try_switch<T>(
        self,
        change: impl FnOnce(H) -> Result<T, Error>,
    ) -> Result<super::Driver<R, T>, Error> {
        Ok(super::Driver {
            half: change(self.half)?,
            matrix: self.matrix,
            pending: self.pending,
            due: self.due,
            displayed: self.displayed,
            radio: self.radio,
        })
    }
}

impl super::Cable for RadioStartup<'_> {
    fn watch_ready(&self, now: u32) -> bool {
        !self.quiet(now)
    }

    fn wireless<R: super::idle::Wait>(
        driver: &mut super::Driver<R, Self>,
        scheduler: &mut super::idle::Scheduler,
    ) -> Option<Result<(), Error>> {
        (!driver.half.on_cable()).then(|| driver.startup_cycle(scheduler))
    }

    fn cable(&mut self) -> &mut crate::Half {
        self.cable()
    }

    fn radio_event(&mut self, now: u32, frame: Frame<'_>) -> Result<(), Error> {
        self.accept(now, frame)
    }

    fn schedule_radio(&mut self, now: u32, link: &mut Link) -> Result<Option<u32>, Error> {
        link.advance_startup(now, self)?;
        Ok(self.wake_in_ms(now))
    }
}

impl<R, H: super::Cable> super::Driver<R, H> {
    pub(super) fn settle_radio(&mut self, now: u32) -> Result<Option<u32>, Error> {
        let mut result = Ok(());
        let wake = self.radio.link.settle(now, |frame| {
            result = self.half.radio_event(now, frame);
        });
        result.map(|_| wake)
    }

    pub(super) fn key_priority(&mut self) -> bool {
        let half = self.half.cable();
        half.online()
            && (half.sent != Some(half.keys.stable)
                || self
                    .due
                    .or(half.last_poll)
                    .is_some_and(|now| half.key_due(now)))
    }
}

impl super::Cable for Radio<'_> {
    fn watch_ready(&self, now: u32) -> bool {
        !self.quiet(now)
    }

    fn wireless<R: super::idle::Wait>(
        driver: &mut super::Driver<R, Self>,
        scheduler: &mut super::idle::Scheduler,
    ) -> Option<Result<(), Error>> {
        (!driver.half.parked).then(|| driver.wireless_cycle(scheduler))
    }

    fn cable(&mut self) -> &mut crate::Half {
        self.cable()
    }

    fn radio_event(&mut self, now: u32, frame: Frame<'_>) -> Result<(), Error> {
        self.receive_at(now, frame)
    }

    fn schedule_radio(&mut self, now: u32, link: &mut Link) -> Result<Option<u32>, Error> {
        if self.pipe() == Pipe::Restarted {
            link.offer_setup(now, self)?;
            return Ok(self.recovery_wake(now));
        }
        Ok(None)
    }
}

pub(super) struct Bus {
    pub(super) link: Link,
    watching: bool,
    bytes: [u8; MAX_FRAME],
    len: usize,
}

impl Default for Bus {
    fn default() -> Self {
        Self {
            link: Link::default(),
            watching: false,
            bytes: [0; MAX_FRAME],
            len: 0,
        }
    }
}

impl Bus {
    pub(super) fn watch_ready(&mut self, regs: &mut impl Registers, watch: bool) {
        if self.watching != watch {
            let alias = if watch { 0x2000 } else { 0x3000 };
            regs.write(PROC0_INTE3 + alias, READY_RISE);
            self.watching = watch;
        }
        if watch {
            let flags = regs.read(INTR3);
            let rising = flags & READY_RISE != 0;
            if rising {
                regs.write(INTR3, READY_RISE);
            }
            self.link.observe_ready((flags & READY_HIGH != 0, rising));
        }
    }

    pub(super) fn active(&self) -> bool {
        self.len != 0
    }

    pub(super) fn ready(&self) -> bool {
        !matches!(self.link.transfer(), Transfer::Idle | Transfer::Blocked)
    }

    fn release(&mut self, port: &mut Port<impl Registers>) {
        port.set(RADIO_CS, true);
        port.shift = None;
        self.len = 0;
    }

    pub(super) fn service(
        &mut self,
        port: &mut Port<impl Registers>,
        mut deliver: impl FnMut(Frame<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if !self.active() {
            let Transfer::Header(header) = self.link.transfer() else {
                return Err(Error::UnexpectedCommand);
            };
            port.select(RADIO_CS)?;
            self.bytes[..2].copy_from_slice(&header);
            self.len = 2;
            port.start_shift();
        }
        match port.progress(&mut self.bytes[..self.len]) {
            Ok(false) => return Ok(()),
            Err(error) => {
                self.release(port);
                self.link = Link::default();
                port.reset_peripherals(1 << 16)?;
                return Err(error);
            }
            Ok(true) => (),
        }

        let body = matches!(
            self.link.transfer(),
            Transfer::ReadBody(_) | Transfer::WriteBody(_)
        );
        let len = self.len;
        if body {
            self.release(port);
        }
        let mut received = Ok(());
        let result = self.link.complete(&self.bytes[..len], |frame| {
            let result = deliver(frame);
            received = received.and(result);
        });
        if body {
            return result.and(received);
        }
        self.len = match self.link.transfer() {
            Transfer::WriteBody(bytes) => {
                self.bytes[..bytes.len()].copy_from_slice(bytes);
                bytes.len()
            }
            Transfer::ReadBody(len) => {
                self.bytes[..len].fill(255);
                len
            }
            _ => {
                self.release(port);
                return result;
            }
        };
        port.start_shift();
        Ok(())
    }
}
