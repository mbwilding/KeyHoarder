use super::SIZE;

pub const SAVE_DELAY_MS: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Idle,
    Erase,
    Write,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Rejected,
    CallbackError,
}

#[derive(Clone)]
pub struct Eeprom {
    pages: [u8; SIZE],
    buffer: [u8; SIZE],
    dirty: bool,
    pending: bool,
    timer: Option<u32>,
    operation: Operation,
}

impl Eeprom {
    pub fn begin(pages: [u8; SIZE]) -> Self {
        Self {
            pages,
            buffer: pages,
            dirty: false,
            pending: false,
            timer: None,
            operation: Operation::Idle,
        }
    }

    pub fn pages(&self) -> &[u8; SIZE] {
        &self.pages
    }

    pub fn buffer(&self) -> &[u8; SIZE] {
        &self.buffer
    }

    pub fn timer_start(&self) -> Option<u32> {
        self.timer
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn put(&mut self, data: &[u8; SIZE]) {
        assert_eq!(self.operation, Operation::Idle);
        if self.buffer != *data {
            self.buffer = *data;
            self.dirty = true;
        }
    }

    pub fn commit(&mut self, now_ms: u32) {
        assert_eq!(self.operation, Operation::Idle);
        if self.dirty {
            self.pending = true;
            if self.timer.is_some() {
                self.timer = Some(now_ms);
            }
        }
    }

    pub fn poll(&mut self, now_ms: u32) -> Operation {
        if self.operation == Operation::Idle {
            let start = *self.timer.get_or_insert(now_ms);
            if now_ms.wrapping_sub(start) > SAVE_DELAY_MS {
                self.timer = None;
                return self.flush();
            }
        }
        self.operation
    }

    /// Start the immediate update used by reset_mcu. A reset itself discards the buffer.
    pub fn flush(&mut self) -> Operation {
        if self.pending && self.operation == Operation::Idle {
            self.operation = Operation::Erase;
        }
        self.operation
    }

    /// Supply the outcome of the current operation. An error callback never sets the stock completion flag.
    pub fn finish(&mut self, outcome: Outcome) -> Operation {
        self.finish_at(outcome, self.timer.unwrap_or_default())
    }

    /// Use the cycle clock when execution continues after an immediate update.
    pub fn finish_at(&mut self, outcome: Outcome, now_ms: u32) -> Operation {
        use Operation::*;
        use Outcome::*;
        self.operation = match (self.operation, outcome) {
            (Idle | Blocked, _) => panic!("no outstanding EEPROM operation"),
            (_, CallbackError) => Blocked,
            (Erase, Completed) => {
                self.pages.fill(0xff);
                Write
            }
            (Erase, Rejected) => Write,
            (Write, Rejected) => Idle,
            (Write, Completed) => {
                for (stored, new) in self.pages.iter_mut().zip(&self.buffer) {
                    *stored &= new;
                }
                self.pending = false;
                if self.timer.is_some() {
                    self.timer = Some(now_ms);
                }
                Idle
            }
        };
        self.operation
    }
}
