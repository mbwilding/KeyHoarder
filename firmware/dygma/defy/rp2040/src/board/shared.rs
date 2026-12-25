use super::{Error, IO, Pins, Port, RADIO_CS, Registers};
use crate::coprocessor::{
    Frame, MAX_FRAME, RESTARTED, Startup, StartupState,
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

pub(super) struct Monitored {
    pub(super) half: crate::Half,
    pub(super) startup: Startup,
    pub(super) retry: bool,
}

impl super::Cable for Monitored {
    fn cable(&mut self) -> &mut crate::Half {
        &mut self.half
    }

    fn watch_ready(&self, now: u32) -> bool {
        !self.startup.quiet(now)
            && matches!(self.startup.outcome(), None | Some(StartupState::Ready))
    }

    fn radio_event(&mut self, now: u32, frame: Frame<'_>) -> Result<(), Error> {
        if frame.command == RESTARTED {
            self.startup.accept(now, frame)?;
            self.half.clear_battery();
            return Ok(());
        }
        if self.startup.outcome() == Some(StartupState::Ready) {
            self.half.battery_event(frame)
        } else {
            self.startup.accept(now, frame)
        }
    }

    fn schedule_radio(&mut self, now: u32, link: &mut Link) -> Result<Option<u32>, Error> {
        match link.probe(now, &mut self.startup)? {
            StartupState::Ready => {
                self.retry = true;
                link.wired_battery(now, &mut self.half)
            }
            StartupState::TimedOut | StartupState::Restarted if self.retry => {
                self.retry = false;
                link.reset_session();
                Ok(Some(self.startup.retry_monitor(now)))
            }
            StartupState::WaitMs(delay) => Ok(Some(delay)),
            _ => Ok(None),
        }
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
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    fn note_transport(&mut self, (kind, code): (u32, u16)) {
        self.note_fault(kind, code);
    }

    fn watch_ready(&self, now: u32) -> bool {
        self.paired() && !self.quiet(now)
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
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        {
            self.seen = frame.command;
        }
        let result = self.receive_at(now, frame);
        #[cfg(any(
            test,
            all(feature = "dock-budget", target_arch = "arm", target_os = "none")
        ))]
        if let Err(_error) = result {
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            {
                self.note_fault(_error as u32 + 1, self.seen);
            }
            self.contain_fault();
            return Ok(());
        }
        result
    }

    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    fn contain_fault(&mut self) -> bool {
        self.contain_fault();
        true
    }

    fn schedule_radio(&mut self, now: u32, link: &mut Link) -> Result<Option<u32>, Error> {
        #[cfg(any(
            test,
            all(feature = "dock-budget", target_arch = "arm", target_os = "none")
        ))]
        if self.parked
            && let Some(delay) = self.retry_cold_start(now)
        {
            if delay > 0 {
                return Ok(Some(delay));
            }
            link.reset_session();
        }
        if self.pipe() == Pipe::Restarted {
            link.offer_setup(now, self)?;
            return Ok(self.recovery_wake(now));
        }
        if self.parked && matches!(self.pipe(), Pipe::Up | Pipe::Down) {
            return link.wired_battery(now, self.cable());
        }
        Ok(None)
    }
}

pub(super) struct Bus {
    #[cfg(any(test, feature = "mixed-budget"))]
    pub(super) wired_error: bool,
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    released: Option<u32>,
    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) fault: (u32, u16),
    pub(super) link: Link,
    watching: bool,
    bytes: [u8; MAX_FRAME],
    len: usize,
}

impl Default for Bus {
    fn default() -> Self {
        Self {
            #[cfg(any(test, feature = "mixed-budget"))]
            wired_error: false,
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            released: None,
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            fault: (0, 0),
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

    #[cfg(all(
        feature = "dock-budget",
        feature = "mixed-budget",
        any(test, target_os = "none")
    ))]
    pub(super) fn abandon(&mut self) {
        self.len = 0;
        self.link.reset_session();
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
        deliver: impl FnMut(Frame<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.service_with::<false>(port, deliver)
    }

    pub(super) fn service_with<const PROBE: bool>(
        &mut self,
        port: &mut Port<impl Registers>,
        mut deliver: impl FnMut(Frame<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if !self.active() {
            #[cfg(all(
                feature = "dock-budget",
                feature = "mixed-budget",
                any(test, target_os = "none")
            ))]
            if let Some(last) = self.released {
                if self.link.waiting()
                    && port.regs.read(super::TIMER).wrapping_sub(last) < super::REARM_US
                {
                    return Ok(());
                }
                self.released = None;
            }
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
                #[cfg(all(
                    feature = "dock-budget",
                    feature = "mixed-budget",
                    any(test, target_os = "none")
                ))]
                {
                    let done = port.shift.as_ref().map_or(0, |s| s.received);
                    self.fault = (10, (self.len << 8 | done) as u16);
                }
                self.release(port);
                self.link.reset_session();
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
        let sink = |frame: Frame<'_>| {
            let result = deliver(frame);
            received = received.and(result);
        };
        // One decoder for every caller, to fit the dock package.
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        let mut sink = sink;
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        let sink: &mut dyn FnMut(Frame<'_>) = &mut sink;
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        let phase = self.link.phase();
        let result = self.link.complete(&self.bytes[..len], sink);
        #[cfg(all(
            feature = "dock-budget",
            feature = "mixed-budget",
            any(test, target_os = "none")
        ))]
        if result.is_err() {
            self.fault = (phase, u16::from_be_bytes([self.bytes[0], self.bytes[1]]));
        }
        // A malformed probe reply leaves the startup deadline in charge of cable fallback.
        let result = if PROBE { Ok(()) } else { result.and(received) };
        if body {
            return result;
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
                #[cfg(all(
                    feature = "dock-budget",
                    feature = "mixed-budget",
                    any(test, target_os = "none")
                ))]
                if self.link.waiting() {
                    self.released = Some(port.regs.read(super::TIMER));
                }
                return result;
            }
        };
        port.start_shift();
        Ok(())
    }
}
