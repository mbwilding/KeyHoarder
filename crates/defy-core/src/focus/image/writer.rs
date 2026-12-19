//! Cooperative two page writer. The caller supplies readbacks and completion events.
use super::{Encoder, Error, Focus, SIZE, eeprom::SAVE_DELAY_MS, load_fresh, storage};

const HEADER: usize = storage::HEADER as usize;
pub(super) const CHUNK: usize = 256;
pub(super) const TIMEOUT_MS: u32 = 500;
const RETRY_MS: u32 = 50;
const ATTEMPTS: u8 = 3;

pub(super) fn equal_blocks(a: &[u8], b: &[u8]) -> bool {
    let (left, left_tail) = a.as_chunks::<16>();
    let (right, right_tail) = b.as_chunks::<16>();
    left_tail == right_tail
        && left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(x, y)| u128::from_ne_bytes(*x) == u128::from_ne_bytes(*y))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Image(Error),
    Rejected,
    Callback,
    Timeout,
    EraseMismatch,
    WriteMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Success,
    Rejected,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Idle,
    Wait(u32),
    More,
    Submitted(u64),
    ResetReady,
    Fault(Failure),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step<'a> {
    Idle,
    Wait(u32),
    Progress,
    Erase {
        ticket: u64,
    },
    Program {
        ticket: u64,
        offset: usize,
        bytes: &'a [u8],
    },
    ResetReady,
    Fault(Failure),
}

#[derive(Clone, Copy)]
enum Check {
    Unchanged,
    Erased,
    Body,
    Final,
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Encode(Encoder),
    Check(Check, usize),
    Erase,
    Program(usize),
    Retry(u32),
    Fault(Failure),
}

pub struct Writer {
    pub focus: Focus,
    save: Save,
}

pub struct Save {
    transfer: Transfer,
    edited: Option<u32>,
    reset: bool,
    #[cfg(not(target_os = "none"))]
    ble: super::ble::Pending,
    #[cfg(not(target_os = "none"))]
    metadata: super::eeprom::MetadataTimers,
    #[cfg(not(target_os = "none"))]
    flush: bool,
}

pub enum Input<'a> {
    Live(&'a mut Focus),
    Read(super::Read<'a>),
    #[cfg(not(target_os = "none"))]
    Reboot(&'a mut Focus),
}

pub struct Transfer {
    snapshot: [u8; SIZE],
    phase: Phase,
    ticket: u64,
    started: Option<u32>,
    attempts: u8,
}

#[derive(Default)]
pub struct WriterStorage {
    parser: Option<Focus>,
    save: Option<Save>,
}

impl WriterStorage {
    pub fn open(&mut self, pages: &[u8; SIZE]) -> Result<(&mut Focus, &mut Save), Error> {
        if self.save.is_some() {
            return Err(Error::AlreadyOpen);
        }
        self.load(pages)?;
        self.snapshot(pages);
        Ok((self.parser.as_mut().unwrap(), self.save.as_mut().unwrap()))
    }

    // Keep the parser and snapshot temporaries in separate stack frames.
    #[inline(never)]
    fn load(&mut self, pages: &[u8; SIZE]) -> Result<(), Error> {
        self.parser = Some(Focus::default());
        if let Err(error) = load_fresh(self.parser.as_mut().unwrap(), pages, false) {
            self.parser = None;
            return Err(error);
        }
        Ok(())
    }

    #[inline(never)]
    fn snapshot(&mut self, pages: &[u8; SIZE]) {
        self.save = Some(Save::new(pages));
    }
}

impl Writer {
    #[inline(never)]
    pub fn open(pages: &[u8; SIZE]) -> Result<Self, Error> {
        let mut focus = Focus::default();
        load_fresh(&mut focus, pages, false)?;
        Ok(Self {
            focus,
            save: Save::new(pages),
        })
    }

    pub fn request_reset(&mut self) {
        self.save.request_reset();
    }

    pub fn parts(&mut self) -> (&mut Focus, &mut Save) {
        (&mut self.focus, &mut self.save)
    }

    /// After erase submission CDC can borrow Focus while the frozen image is in flight.
    pub fn split_active(&mut self) -> Option<(&mut Focus, &mut Transfer)> {
        Some((&mut self.focus, self.save.active()?))
    }

    pub fn complete(&mut self, now: u32, ticket: u64, result: Completion) -> bool {
        self.save.complete(now, ticket, result)
    }

    /// Poll after each completed Focus frame, completion, timer or cooperative yield.
    pub fn poll(&mut self, now: u32, pages: &[u8; SIZE]) -> Step<'_> {
        self.save.poll(&mut self.focus, now, pages)
    }
}

impl Save {
    pub(super) fn reserve_marker(&mut self) -> u64 {
        assert!(self.finished());
        self.transfer.ticket += 1;
        self.transfer.ticket
    }

    pub(super) fn current_ticket(&self) -> u64 {
        self.transfer.ticket
    }

    pub(super) fn finished(&self) -> bool {
        matches!(self.transfer.phase, Phase::Idle)
    }

    pub(super) fn copy_snapshot(&mut self, now: u32, pages: &[u8; SIZE]) -> Step<'_> {
        assert!(self.finished());
        self.transfer.attempts = 0;
        self.transfer.phase = Phase::Erase;
        self.transfer.poll(now, pages)
    }

    pub fn request_reset(&mut self) {
        self.reset = true;
    }

    fn new(pages: &[u8; SIZE]) -> Self {
        Self {
            transfer: Transfer {
                snapshot: *pages,
                phase: Phase::Idle,
                ticket: 0,
                started: None,
                attempts: 0,
            },
            edited: None,
            reset: false,
            #[cfg(not(target_os = "none"))]
            ble: Default::default(),
            #[cfg(not(target_os = "none"))]
            metadata: Default::default(),
            #[cfg(not(target_os = "none"))]
            flush: false,
        }
    }

    pub fn active(&mut self) -> Option<&mut Transfer> {
        let transfer = &mut self.transfer;
        if transfer.attempts == 0 || matches!(transfer.phase, Phase::Idle | Phase::Fault(_)) {
            return None;
        }
        Some(transfer)
    }

    pub fn complete(&mut self, now: u32, ticket: u64, result: Completion) -> bool {
        self.transfer.complete(now, ticket, result)
    }

    /// Use the paired parser from Writer::parts whenever CDC releases its borrow.
    pub fn poll(&mut self, focus: &mut Focus, now: u32, pages: &[u8; SIZE]) -> Step<'_> {
        self.poll_input(&mut Input::Live(focus), now, pages)
    }

    /// Record an accepted edit even when this turn already used its storage step.
    pub fn observe(&mut self, input: &mut Input<'_>, now: u32) -> bool {
        let commit = match input {
            Input::Live(focus) => &mut focus.image_commit,
            #[cfg(not(target_os = "none"))]
            Input::Reboot(focus) => &mut focus.image_commit,
            Input::Read(read) => &mut *read.commit,
        };
        if !core::mem::take(commit) {
            return false;
        }
        self.changed(now);
        true
    }

    #[cfg(not(target_os = "none"))]
    pub fn metadata_cycle(
        &mut self,
        now: u32,
        triggers: super::eeprom::Metadata,
    ) -> super::eeprom::Metadata {
        self.metadata.cycle(now, triggers, &mut self.edited)
    }

    #[cfg(not(target_os = "none"))]
    pub fn edit_ble(
        &mut self,
        edit: super::ble::Edit<'_>,
        now: u32,
    ) -> Result<(), super::ble::Error> {
        if self.ble.queue(&self.transfer.snapshot, edit)? {
            self.changed(now);
        }
        Ok(())
    }

    #[cfg(not(target_os = "none"))]
    pub fn request_flush(&mut self) {
        self.flush = self.edited.is_some() || self.preparing();
    }

    fn preparing(&self) -> bool {
        let transfer = &self.transfer;
        matches!(
            transfer.phase,
            Phase::Encode(_) | Phase::Check(Check::Unchanged, _)
        ) || (matches!(transfer.phase, Phase::Erase) && transfer.attempts == 0)
    }

    fn changed(&mut self, now: u32) {
        self.edited = Some(now);
        if self.preparing() {
            self.transfer.phase = Phase::Idle;
        }
    }

    pub fn poll_input(&mut self, input: &mut Input<'_>, now: u32, pages: &[u8; SIZE]) -> Step<'_> {
        self.observe(input, now);
        let reset = self.reset;
        #[cfg(not(target_os = "none"))]
        let reset = reset || matches!(input, Input::Reboot(_));
        let transfer = &mut self.transfer;
        match transfer.phase {
            Phase::Idle => {
                let Some(last) = self.edited else {
                    return if reset { Step::ResetReady } else { Step::Idle };
                };
                let elapsed = now.wrapping_sub(last);
                let immediate = reset;
                #[cfg(not(target_os = "none"))]
                let immediate = immediate || self.flush;
                if !immediate && elapsed <= SAVE_DELAY_MS {
                    return Step::Wait(SAVE_DELAY_MS + 1 - elapsed);
                }
                self.edited = None;
                #[cfg(not(target_os = "none"))]
                self.ble.apply(&mut transfer.snapshot);
                transfer.attempts = 0;
                transfer.phase = Phase::Encode(Encoder::Start);
                Step::Progress
            }
            Phase::Encode(encoder) => {
                let result = match input {
                    Input::Live(focus) => encoder.advance(focus, &mut transfer.snapshot),
                    #[cfg(not(target_os = "none"))]
                    Input::Reboot(focus) => encoder.advance(focus, &mut transfer.snapshot),
                    Input::Read(read) => encoder.encode(read.fields, &mut transfer.snapshot),
                };
                transfer.phase = match result {
                    Ok(Some(next)) => Phase::Encode(next),
                    Ok(None) => Phase::Check(Check::Unchanged, 0),
                    Err(error) => Phase::Fault(Failure::Image(error)),
                };
                Step::Progress
            }
            #[cfg(not(target_os = "none"))]
            Phase::Check(Check::Unchanged, offset) => {
                transfer.check(now, pages, Check::Unchanged, offset);
                if matches!(transfer.phase, Phase::Idle) {
                    self.flush = false;
                }
                Step::Progress
            }
            _ => {
                #[cfg(not(target_os = "none"))]
                if matches!(transfer.phase, Phase::Erase) && transfer.attempts == 0 {
                    self.flush = false;
                }
                transfer.poll(now, pages)
            }
        }
    }
}

impl Transfer {
    fn retry(&mut self, now: u32, reason: Failure) {
        self.phase = if self.attempts >= ATTEMPTS {
            Phase::Fault(reason)
        } else {
            Phase::Retry(now)
        };
    }

    fn expire(&mut self) {
        self.started = None;
        self.phase = Phase::Fault(Failure::Timeout);
    }

    /// An unconfirmed operation may still be running. Never issue another after timeout.
    pub fn complete(&mut self, now: u32, ticket: u64, result: Completion) -> bool {
        let Some(start) = self.started else {
            return false;
        };
        if self.ticket != ticket {
            return false;
        }
        if now.wrapping_sub(start) >= TIMEOUT_MS {
            self.expire();
            return false;
        }
        self.started = None;
        match result {
            Completion::Rejected => self.retry(now, Failure::Rejected),
            Completion::Failed => self.retry(now, Failure::Callback),
            Completion::Success => {
                self.phase = match self.phase {
                    Phase::Erase => Phase::Check(Check::Erased, 0),
                    Phase::Program(0) => Phase::Check(Check::Final, 0),
                    Phase::Program(offset) => {
                        let end = Self::end(offset);
                        if end == SIZE {
                            Phase::Check(Check::Body, 0)
                        } else {
                            Phase::Program(end)
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
        true
    }

    pub(super) fn pending(&self, ticket: u64) -> Option<Step<'_>> {
        if self.started.is_none() || ticket != self.ticket {
            return None;
        }
        match self.phase {
            Phase::Erase => Some(Step::Erase { ticket }),
            Phase::Program(offset) => Some(Step::Program {
                ticket,
                offset,
                bytes: &self.snapshot[offset..Self::end(offset)],
            }),
            _ => None,
        }
    }

    fn end(offset: usize) -> usize {
        if offset == 0 {
            HEADER
        } else {
            (offset / CHUNK + 1) * CHUNK
        }
    }

    fn check(&mut self, now: u32, pages: &[u8; SIZE], check: Check, offset: usize) {
        let end = offset + CHUNK;
        let matches = match check {
            Check::Erased => equal_blocks(&pages[offset..end], &[0xff; CHUNK]),
            Check::Body if offset == 0 => {
                pages[..HEADER] == [0xff; HEADER]
                    && equal_blocks(&pages[HEADER..end], &self.snapshot[HEADER..end])
            }
            _ => equal_blocks(&pages[offset..end], &self.snapshot[offset..end]),
        };
        if !matches {
            match check {
                Check::Unchanged => self.phase = Phase::Erase,
                Check::Erased => self.retry(now, Failure::EraseMismatch),
                Check::Body | Check::Final => self.retry(now, Failure::WriteMismatch),
            }
        } else if end < SIZE {
            self.phase = Phase::Check(check, end);
        } else {
            self.phase = match check {
                Check::Unchanged | Check::Final => Phase::Idle,
                Check::Erased => Phase::Program(HEADER),
                Check::Body => Phase::Program(0),
            };
        }
    }

    /// Idle ends this transfer only. Rejoin the writer before testing reset readiness.
    pub fn poll(&mut self, now: u32, pages: &[u8; SIZE]) -> Step<'_> {
        if let Some(start) = self.started {
            let elapsed = now.wrapping_sub(start);
            if elapsed < TIMEOUT_MS {
                return Step::Wait(TIMEOUT_MS - elapsed);
            }
            self.expire();
        }
        match self.phase {
            Phase::Fault(reason) => Step::Fault(reason),
            Phase::Idle => Step::Idle,
            Phase::Encode(_) => unreachable!(),
            Phase::Retry(start) => {
                let elapsed = now.wrapping_sub(start);
                if elapsed < RETRY_MS {
                    return Step::Wait(RETRY_MS - elapsed);
                }
                self.phase = Phase::Erase;
                Step::Progress
            }
            Phase::Check(check, offset) => {
                self.check(now, pages, check, offset);
                Step::Progress
            }
            Phase::Erase | Phase::Program(_) => {
                self.started = Some(now);
                self.ticket += 1;
                if matches!(self.phase, Phase::Erase) {
                    self.attempts += 1;
                }
                self.pending(self.ticket).unwrap()
            }
        }
    }
}

#[cfg(test)]
mod tests;
