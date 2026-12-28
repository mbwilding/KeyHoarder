use crate::SLOT_SIZE;

pub const WIRELESS_NEURON: u8 = 5;
pub const WIRED_NEURON: u8 = 7;

const HEADER: usize = 2;
pub const SLOTS: usize = 4;
pub const MAX_TRANSFER: usize = HEADER + SLOTS * SLOT_SIZE;

const SEND_START: u8 = 0x01;
const RECV_START: u8 = 0x02;
const DATA: u8 = 0x03;
const OK: u8 = 0x80;
const ERR: u8 = 0x81;
const READY: u8 = 0x82;
const OK_BUSY: u8 = 0x83;
const BUSY: u8 = 0x84;
const DATA_READY: u8 = 0x85;

type Slot = [u8; SLOT_SIZE];

#[derive(Default)]
struct Batch {
    slots: [Slot; SLOTS],
    next: usize,
    count: usize,
}

impl Batch {
    fn empty(&self) -> bool {
        self.next == self.count
    }

    fn load(&mut self, slots: &[Slot]) {
        self.slots[..slots.len()].copy_from_slice(slots);
        self.next = 0;
        self.count = slots.len();
    }
}

enum State {
    Startup(u8),
    Listening,
    Receiving,
    Saturated,
}

/// Replies that do not require consuming an outbound slot or allocating a second batch.
#[derive(Clone, Copy, Default)]
pub enum Rearm {
    #[default]
    Wait,
    Backlogged,
    ReceivingBacklog,
    Listening,
    Idle,
    Receiving,
}

impl Rearm {
    /// Next plan after an immediately answered two byte transfer.
    pub fn after_header(self, header: [u8; HEADER]) -> Option<Self> {
        match (self, header) {
            (Self::Wait, _) => None,
            (Self::Backlogged | Self::ReceivingBacklog, [2, SEND_START]) => {
                Some(Self::ReceivingBacklog)
            }
            (_, [2, SEND_START]) => Some(Self::Receiving),
            (Self::Idle | Self::Receiving | Self::ReceivingBacklog, [0xff, 0xff]) => Some(self),
            _ => None,
        }
    }

    pub fn reply(self, rx: &[u8], unchanged: bool) -> Option<[u8; HEADER]> {
        if matches!(self, Self::Wait) || !(HEADER..=MAX_TRANSFER).contains(&rx.len()) {
            return None;
        }
        let len = usize::from(rx[0]);
        let status = match (self, rx[1]) {
            (_, SEND_START) if len == HEADER => OK,
            (Self::Receiving, DATA)
                if len > HEADER && len <= rx.len() && (len - HEADER).is_multiple_of(SLOT_SIZE) =>
            {
                OK
            }
            (Self::Receiving | Self::ReceivingBacklog, _) if rx == [0xff; HEADER] => OK,
            (Self::Idle, _) if unchanged && rx == [0xff; HEADER] => READY,
            _ => return None,
        };
        Some([HEADER as u8, status])
    }
}

pub struct Link {
    state: State,
    reply: [u8; HEADER + SLOT_SIZE],
    pending: Option<Slot>,
    input: Batch,
    cache: Batch,
}

impl Default for Link {
    fn default() -> Self {
        let mut reply = [0; HEADER + SLOT_SIZE];
        reply[..HEADER].copy_from_slice(&[HEADER as u8, READY]);
        Self {
            state: State::Startup(0),
            reply,
            pending: None,
            input: Batch::default(),
            cache: Batch::default(),
        }
    }
}

impl Link {
    pub fn rearm(&self) -> Rearm {
        match self.state {
            State::Saturated => Rearm::Wait,
            State::Receiving if !self.input.empty() => Rearm::ReceivingBacklog,
            _ if !self.input.empty() => Rearm::Backlogged,
            State::Receiving => Rearm::Receiving,
            State::Listening if self.reply[1] == READY && self.pending.is_none() => Rearm::Idle,
            _ => Rearm::Listening,
        }
    }

    /// The bytes to arm before the half asserts chip select.
    pub fn response(&self) -> &[u8] {
        &self.reply[..usize::from(self.reply[0])]
    }

    pub fn can_queue(&self) -> bool {
        self.pending.is_none()
    }

    pub fn replace_tx(&mut self, slot: Option<Slot>) {
        self.pending = slot;
    }

    pub fn queue(&mut self, slot: Slot) -> Result<(), Slot> {
        if !self.can_queue() {
            return Err(slot);
        }
        self.pending = Some(slot);
        Ok(())
    }

    pub fn peek(&self) -> Option<&Slot> {
        (!self.input.empty()).then(|| &self.input.slots[self.input.next])
    }

    pub fn reject_received(&mut self) {
        if matches!(self.reply[..HEADER], [2, OK | OK_BUSY]) {
            self.reply[1] = ERR;
        }
    }

    /// Raw slot. Validate with Packet::from_spi_slot before dispatch.
    pub fn pop(&mut self) -> Option<Slot> {
        if self.input.empty() {
            return None;
        }
        let slot = self.input.slots[self.input.next];
        self.input.next += 1;
        if self.input.empty() && !self.cache.empty() {
            core::mem::swap(&mut self.input, &mut self.cache);
        }
        Some(slot)
    }

    /// Call before a transfer. A shorter one cannot have read the armed slot, so send it again.
    pub fn keep_unread(&mut self, rx: &[u8]) {
        let armed = self.response().len();
        if armed > HEADER && rx.len() < armed && self.pending.is_none() {
            self.pending = self.reply[HEADER..].try_into().ok();
        }
    }

    /// Complete one transaction and prepare the reply for the next one.
    pub fn transfer(&mut self, rx: &[u8]) {
        self.transfer_with(rx, None::<fn() -> Option<Slot>>);
    }

    /// Advertise an additional slot but only build it on an accepted read grant.
    pub fn transfer_with(&mut self, rx: &[u8], next: Option<impl FnOnce() -> Option<Slot>>) {
        if matches!(self.state, State::Saturated) {
            // The receiver was disabled when this transaction was armed.
            self.status(BUSY);
            return;
        }
        if !(HEADER..=MAX_TRANSFER).contains(&rx.len()) {
            self.status(ERR);
            return;
        }

        // A half awaiting a grant lost on reboot leaves that wait on BUSY.
        if let State::Startup(polls) = self.state
            && rx == [0xff; HEADER]
            && self.pending.is_none()
            && next.is_none()
        {
            if polls == 2 {
                self.status(BUSY);
            } else {
                self.state = State::Startup(polls + 1);
            }
            return;
        }

        let len = usize::from(rx[0]);
        match rx[1] {
            SEND_START | RECV_START if len != HEADER => self.status(ERR),
            SEND_START => self.receive_start(),
            RECV_START => {
                if self.pending.is_none() {
                    self.pending = next.and_then(|build| build());
                }
                self.send();
            }
            DATA if matches!(self.state, State::Receiving) => self.receive(rx.get(HEADER..len)),
            DATA => self.status(ERR),
            _ if matches!(self.state, State::Receiving) => self.receive_start(),
            _ if self.pending.is_some() || next.is_some() => self.status(DATA_READY),
            _ => self.status(READY),
        }
    }

    fn status(&mut self, code: u8) {
        self.reply[..HEADER].copy_from_slice(&[HEADER as u8, code]);
        self.state = if self.cache.empty() {
            State::Listening
        } else {
            State::Saturated
        };
    }

    fn receive_start(&mut self) {
        self.status(OK);
        self.state = State::Receiving;
    }

    fn receive(&mut self, bytes: Option<&[u8]>) {
        let Some(bytes) = bytes else {
            self.status(ERR);
            return;
        };
        let (slots, remainder) = bytes.as_chunks::<SLOT_SIZE>();
        if slots.is_empty() || !remainder.is_empty() {
            self.status(ERR);
        } else if self.input.empty() {
            self.input.load(slots);
            self.status(OK);
        } else {
            self.cache.load(slots);
            self.status(OK_BUSY);
        }
    }

    fn send(&mut self) {
        self.status(DATA);
        if let Some(slot) = self.pending.take() {
            self.reply[0] = self.reply.len() as u8;
            self.reply[HEADER..].copy_from_slice(&slot);
        }
    }
}
