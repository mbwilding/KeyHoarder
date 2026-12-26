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
    faulted: bool,
}

/// Setup has its own deadline, so stray frames before it completes are harmless.
fn accept(scanner: &mut Scanner, faulted: &mut bool, now: u32, frame: Frame<'_>) {
    *faulted |= scanner.accept_radio(now, frame).is_err() && scanner.radio_configured();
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
        self.faulted = false;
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
            faulted: false,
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
                state.faulted |= scanner
                    .service_cable(now, rows, |slot| state.cable.offer(slot))
                    .is_err();
            }
        }
        let now = clock.now_ms();
        if !self.poll_pwm()? {
            return Ok(false);
        }
        let port = &mut self.matrix.0;
        if let Some(scanner) = &mut state.scanner {
            let faulted = &mut state.faulted;
            let mut transport = Ok(false);
            if self.radio.active() {
                transport = self
                    .radio
                    .service(port, |frame| {
                        accept(scanner, faulted, now, frame);
                        Ok(())
                    })
                    .map(|()| true);
            } else if port.shift.is_none() {
                let ready =
                    now.wrapping_sub(state.started) >= state.quiet && !scanner.radio_quiet(now);
                self.radio.watch_ready(&mut port.regs, ready);
                self.radio.link.settle(now, |frame| {
                    accept(scanner, faulted, now, frame);
                });
                *faulted |= matches!(
                    self.radio.link.offer_dock(now, scanner)?,
                    StartupState::TimedOut | StartupState::Rejected(_)
                );
                state
                    .cable
                    .receive(|slot| self.radio.link.dock_cable(now, scanner, slot).or(Ok(true)))?;
                if *faulted {
                    *faulted = false;
                    self.radio.link.reset_session();
                    scanner.recover_radio(now);
                } else if self.radio.ready()
                    && (!state.busy && self.due.is_none() || port.rearming())
                {
                    transport = self
                        .radio
                        .service(port, |frame| {
                            accept(scanner, faulted, now, frame);
                            Ok(())
                        })
                        .map(|()| true);
                }
            }
            match transport {
                Ok(false) => (),
                Ok(true) => return Ok(false),
                // A restarting radio does not answer.
                Err(_) if scanner.radio_resetting() => return Ok(false),
                Err(_) => {
                    state.faulted = true;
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
