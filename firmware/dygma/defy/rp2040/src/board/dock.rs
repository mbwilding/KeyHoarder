use super::{Driver, Error, NEURON, Registers, boot::Schedule};
use crate::dock::{Cable, Scanner};

pub(super) struct Session<'a> {
    cable: Cable,
    pub(super) scanner: &'a mut Option<Scanner>,

    quiet: u32,
    timeout: u32,
    started: u32,
    busy: bool,
    pub(super) misses: u8,
}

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
                scanner.service_cable(now, rows, |slot| state.cable.offer(slot))?;
            }
        }
        let now = clock.now_ms();
        if !self.poll_pwm()? {
            return Ok(false);
        }
        let port = &mut self.matrix.0;
        if let Some(scanner) = &mut state.scanner {
            if self.radio.active() {
                self.radio
                    .service(port, |frame| scanner.accept_radio(now, frame))?;
                return Ok(false);
            }
            if port.shift.is_none() {
                let ready = now.wrapping_sub(state.started) >= state.quiet;
                self.radio.watch_ready(&mut port.regs, ready);
                let mut result = Ok(());
                self.radio
                    .link
                    .settle(now, |frame| result = scanner.accept_radio(now, frame));
                result?;
                self.radio.link.offer_dock(now, scanner)?;
                state
                    .cable
                    .receive(|slot| self.radio.link.dock_cable(now, scanner, slot))?;
                if self.radio.ready() && (!state.busy && self.due.is_none() || port.rearming()) {
                    self.radio
                        .service(port, |frame| scanner.accept_radio(now, frame))?;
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
                state.misses = state.misses.saturating_add(1);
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
