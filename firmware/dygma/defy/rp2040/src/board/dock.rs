use super::{Driver, Error, NEURON, Registers, boot::Schedule};
use crate::{
    coprocessor::{Frame, StartupState},
    dock::{Cable, Scanner},
};

pub(super) struct Session<'a> {
    cable: Cable,
    pub(super) scanner: &'a mut Option<Scanner>,

    quiet: u32,
    timeout: u32,
    started: u32,
    busy: bool,
    pub(super) misses: u8,
    missed: u32,
    pub(super) record: Record,
}

/// First fault while docked, kept until the next dock.
#[derive(Clone, Copy, Default)]
pub(super) struct Record {
    joins: u8,
    faults: u8,
    exits: u8,
    progress: u32,
    /// Length of the last session in units of 256 ms.
    quarters: u32,
    first: (u32, u16),
    faulted: bool,
}

impl Record {
    fn note(&mut self, kind: u32, code: u16) {
        self.faults = self.faults.saturating_add(1);
        if self.first.0 == 0 {
            self.first = (kind, code);
        }
    }

    /// Setup has its own deadline, so stray frames before it completes are harmless.
    fn accept(&mut self, scanner: &mut Scanner, now: u32, frame: Frame<'_>) -> Result<(), Error> {
        let command = frame.command;
        if let Err(error) = scanner.accept_radio(now, frame)
            && scanner.radio_configured()
        {
            self.note(error as u32 + 1, command);
            self.faulted = true;
        }
        Ok(())
    }

    #[cfg(feature = "mixed-budget")]
    pub(super) fn exit(&mut self) {
        self.exits = self.exits.saturating_add(1);
    }

    #[cfg(feature = "mixed-budget")]
    /// See docs/defy-handover.md for reading the levels.
    pub(super) fn words(&self) -> (u32, u32) {
        let digit = |n: u8| u32::from(n.min(15));
        let (kind, code) = self.first;
        (
            0x5e << 24
                | digit(self.joins) << 20
                | (kind & 15) << 16
                | digit(self.faults) << 12
                | digit(self.exits) << 8
                | self.progress,
            u32::from(code) << 16 | self.quarters,
        )
    }
}

/// Bluetooth can keep the Neuron from answering for a while. Stock polls again for 400 ms.
const LOST_MS: u32 = 400;

impl<'a> Session<'a> {
    #[cfg(feature = "mixed-budget")]
    pub(super) fn join(&mut self, half: &crate::Half, now: u32) -> Result<(), Error> {
        let address = half.rf_address().ok_or(Error::UnexpectedDevice)?;
        let probe = half.frame[2..].try_into().unwrap();
        let mut scanner =
            Scanner::from_probe(half.side, address, probe, now, self.quiet, self.timeout)?;
        scanner.change_role();
        *self.scanner = Some(scanner);
        self.started = now;
        self.cable = Cable::default();
        self.busy = false;
        self.misses = 0;
        self.record.faulted = false;
        self.record.joins = self.record.joins.saturating_add(1);
        Ok(())
    }

    pub(super) fn new(scanner: &'a mut Option<Scanner>, quiet: u32, timeout: u32) -> Self {
        Self {
            cable: Cable::default(),
            scanner,

            quiet,
            timeout,
            started: 0,
            busy: false,
            misses: 0,
            missed: 0,
            record: Record::default(),
        }
    }
}

impl<R: Registers, H: super::Cable> Driver<R, H> {
    #[inline(always)]
    pub(super) fn dock_cycle(
        &mut self,
        clock: &mut Schedule,
        state: &mut Session,
    ) -> Result<bool, Error> {
        if let Some(now) = clock.scan_due(&self.matrix.0.regs) {
            self.due = Some(now);
            clock.feed(&mut self.matrix.0.regs);
            if let Some(scanner) = &mut state.scanner {
                let rows = self.matrix.sample();
                if let Err(error) = scanner.service_cable(now, rows, |slot| state.cable.offer(slot))
                {
                    state.record.note(error as u32 + 1, 1);
                    state.record.faulted = true;
                }
            }
        }
        let now = clock.now_ms();
        if !self.poll_pwm()? {
            return Ok(false);
        }
        let port = &mut self.matrix.0;
        if let Some(scanner) = &mut state.scanner {
            state.record.progress = scanner.progress();
            state.record.quarters = (now.wrapping_sub(state.started) >> 8).min(0xffff);
            let record = &mut state.record;
            let mut transport = Ok(false);
            if self.radio.active() {
                transport = self
                    .radio
                    .service(port, |frame| record.accept(scanner, now, frame))
                    .map(|()| true);
            } else if port.shift.is_none() {
                let ready =
                    now.wrapping_sub(state.started) >= state.quiet && !scanner.radio_quiet(now);
                self.radio.watch_ready(&mut port.regs, ready);
                self.radio.link.settle(now, |frame| {
                    let _ = record.accept(scanner, now, frame);
                });
                let code = match self.radio.link.offer_dock(now, scanner)? {
                    StartupState::TimedOut => Some(0),
                    StartupState::Rejected(code) => Some(code),
                    _ => None,
                };
                if let Some(code) = code {
                    record.note(7, code);
                    record.faulted = true;
                }
                state.cable.receive(|slot| {
                    self.radio
                        .link
                        .dock_cable(now, scanner, slot)
                        .or_else(|error| {
                            record.note(error as u32 + 1, u16::from_le_bytes([slot[0], slot[1]]));
                            Ok(true)
                        })
                })?;
                if record.faulted {
                    record.faulted = false;
                    self.radio.link.reset_session();
                    scanner.recover_radio(now);
                } else if self.radio.ready()
                    && (!state.busy && self.due.is_none() || port.rearming())
                {
                    transport = self
                        .radio
                        .service(port, |frame| record.accept(scanner, now, frame))
                        .map(|()| true);
                }
            }
            match transport {
                Ok(false) => (),
                Ok(true) => return Ok(false),
                // A restarting radio does not answer.
                Err(_) if scanner.radio_resetting() => return Ok(false),
                Err(_) => {
                    #[cfg(feature = "mixed-budget")]
                    let (kind, code) = self.radio.fault;
                    #[cfg(not(feature = "mixed-budget"))]
                    let (kind, code) = (9, 0);
                    state.record.note(kind, code);
                    state.record.faulted = true;
                    return Ok(false);
                }
            }
        } else {
            state.cable.receive(|probe| {
                let half = self.half.cable();
                *state.scanner = Some(Scanner::from_probe(
                    half.side,
                    half.rf_address().ok_or(Error::UnexpectedDevice)?,
                    probe,
                    now,
                    state.quiet,
                    state.timeout,
                )?);
                state.started = now;
                Ok(true)
            })?;
        }
        if !state.busy && self.due.take().is_some() {
            state.busy = true;
        }
        if state.busy {
            let result = state.cable.advance(|data| port.transfer(NEURON, data));
            if matches!(
                result,
                Err(Error::UnexpectedCommand
                    | Error::Truncated
                    | Error::InvalidCrc
                    | Error::InvalidLength)
            ) {
                if state.misses == 0 {
                    state.missed = now;
                }
                state.misses = if now.wrapping_sub(state.missed) >= LOST_MS {
                    3
                } else {
                    state.misses.max(1)
                };
                state.busy = false;
                state.cable.interrupted();
                return Ok(false);
            }
            state.busy = !result?;
            if !state.busy {
                state.misses = 0;
            }
            if state.busy {
                return Ok(false);
            }
        }
        if let Some(scanner) = &mut state.scanner {
            let idle = port.poll_strip(scanner.local.half.lights())?;
            if let Some(lights) = scanner.repaint() {
                if let Some(strip) = &mut port.strip {
                    strip.refresh();
                }
                self.paint(lights.key_buffer())?;
                return Ok(false);
            }
            return Ok(idle && !self.radio.ready() && self.due.is_none());
        }
        Ok(false)
    }
}
