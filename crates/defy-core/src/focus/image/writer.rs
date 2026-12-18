//! Cooperative host prototype. The caller supplies disposable pages and completion events.
use super::{Encoder, Error, Focus, SIZE, eeprom::SAVE_DELAY_MS, load_fresh, storage};

const HEADER: usize = storage::HEADER as usize;
const CHUNK: usize = 256;
const TIMEOUT_MS: u32 = 500;
const RETRY_MS: u32 = 50;
const ATTEMPTS: u8 = 3;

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
    snapshot: [u8; SIZE],
    edited: Option<u32>,
    reset: bool,
    phase: Phase,
    ticket: u64,
    started: Option<u32>,
    attempts: u8,
}

impl Writer {
    #[inline(never)]
    pub fn open(pages: &[u8; SIZE]) -> Result<Self, Error> {
        let mut focus = Focus::default();
        load_fresh(&mut focus, pages, false)?;
        Ok(Self {
            focus,
            snapshot: *pages,
            edited: None,
            reset: false,
            phase: Phase::Idle,
            ticket: 0,
            started: None,
            attempts: 0,
        })
    }

    pub fn request_reset(&mut self) {
        self.reset = true;
    }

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
            Check::Erased => pages[offset..end] == [0xff; CHUNK],
            Check::Body if offset == 0 => {
                pages[..HEADER] == [0xff; HEADER]
                    && pages[HEADER..end] == self.snapshot[HEADER..end]
            }
            _ => pages[offset..end] == self.snapshot[offset..end],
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

    /// Poll after each completed Focus frame, completion, timer or cooperative yield.
    pub fn poll(&mut self, now: u32, pages: &[u8; SIZE]) -> Step<'_> {
        if core::mem::take(&mut self.focus.image_commit) {
            self.edited = Some(now);
            if matches!(
                self.phase,
                Phase::Encode(_) | Phase::Check(Check::Unchanged, _)
            ) || (matches!(self.phase, Phase::Erase) && self.attempts == 0)
            {
                self.phase = Phase::Idle;
            }
        }
        if let Some(start) = self.started {
            let elapsed = now.wrapping_sub(start);
            if elapsed < TIMEOUT_MS {
                return Step::Wait(TIMEOUT_MS - elapsed);
            }
            self.expire();
        }
        match self.phase {
            Phase::Fault(reason) => Step::Fault(reason),
            Phase::Idle => {
                let Some(last) = self.edited else {
                    return if self.reset {
                        Step::ResetReady
                    } else {
                        Step::Idle
                    };
                };
                let elapsed = now.wrapping_sub(last);
                if !self.reset && elapsed <= SAVE_DELAY_MS {
                    return Step::Wait(SAVE_DELAY_MS + 1 - elapsed);
                }
                self.edited = None;
                self.attempts = 0;
                self.phase = Phase::Encode(Encoder::Start);
                Step::Progress
            }
            Phase::Encode(encoder) => {
                self.phase = match encoder.advance(&mut self.focus, &mut self.snapshot) {
                    Ok(Some(next)) => Phase::Encode(next),
                    Ok(None) => Phase::Check(Check::Unchanged, 0),
                    Err(error) => Phase::Fault(Failure::Image(error)),
                };
                Step::Progress
            }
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
                let ticket = self.ticket;
                if let Phase::Program(offset) = self.phase {
                    Step::Program {
                        ticket,
                        offset,
                        bytes: &self.snapshot[offset..Self::end(offset)],
                    }
                } else {
                    self.attempts += 1;
                    Step::Erase { ticket }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
