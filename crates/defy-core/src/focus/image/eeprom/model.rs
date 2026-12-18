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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub connection: bool,
    pub name: bool,
}

fn due(timer: &mut Option<u32>, triggered: bool, now: u32) -> bool {
    if triggered {
        *timer = Some(now);
    }
    if timer.is_some_and(|start| now.wrapping_sub(start) > 2000) {
        *timer = None;
        return true;
    }
    false
}

#[derive(Clone, Default)]
pub(crate) struct MetadataTimers {
    connection: Option<u32>,
    name: Option<u32>,
}

impl MetadataTimers {
    pub(crate) fn cycle(
        &mut self,
        now_ms: u32,
        triggers: Metadata,
        deadline: &mut Option<u32>,
    ) -> Metadata {
        if deadline.is_some()
            && (self.connection.is_some()
                || self.name.is_some()
                || triggers.connection
                || triggers.name)
        {
            *deadline = Some(now_ms);
        }
        Metadata {
            connection: due(&mut self.connection, triggers.connection, now_ms),
            name: due(&mut self.name, triggers.name, now_ms),
        }
    }
}

#[derive(Clone)]
pub struct Eeprom {
    pages: [u8; SIZE],
    buffer: [u8; SIZE],
    dirty: bool,
    pending: bool,
    timer: Option<u32>,
    metadata: MetadataTimers,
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
            metadata: MetadataTimers::default(),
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
            self.mark_dirty();
        }
    }

    pub(super) fn mark_dirty(&mut self) {
        self.dirty = true;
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

    /// Run before the periodic poll on cycles with the wireless BLE manager enabled.
    pub fn metadata_cycle(&mut self, now_ms: u32, triggers: Metadata) -> Metadata {
        assert_eq!(self.operation, Operation::Idle);
        self.metadata.cycle(now_ms, triggers, &mut self.timer)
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
