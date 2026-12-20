#![no_std]
#![deny(unsafe_code)]

use dygma_protocol::{Error, HAS_KEYS, Packet, ROWS, SLOT_SIZE, Side};

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
mod board;
mod lights;
mod status;
pub use status::{Battery, Status};
pub mod matrix;
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub use board::{Board, StartupError};
pub use lights::Lights;

pub trait Spi {
    /// One chip select assertion, replacing the transmitted bytes with the reply.
    fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error>;
}

type Debounce = split_matrix::debounce::PerKey<ROWS, 5>;

#[derive(PartialEq)]
enum Phase {
    Start,
    Probe,
    Ack,
    Online,
}

#[derive(Clone, Copy)]
enum Outgoing {
    Probe,
    Connect,
    Keys([u8; ROWS]),
}

#[derive(Clone, Copy)]
enum Step {
    Idle,
    Status,
    Request(Outgoing),
    Grant(Outgoing),
    Data(Outgoing),
    Confirm(Outgoing),
    Fresh,
    Read,
    Reply,
}

pub struct Half {
    step: Step,
    retried: bool,
    frame: [u8; 2 + SLOT_SIZE],
    side: Side,
    phase: Phase,
    keys: Debounce,
    sent: Option<[u8; ROWS]>,
    last_poll: Option<u32>,
    started: u32,
    lights: Lights,
    repaint: bool,
}

impl Half {
    pub fn new(side: Side) -> Self {
        Self {
            side,
            step: Step::Idle,
            retried: false,
            frame: [255; 2 + SLOT_SIZE],
            phase: Phase::Start,
            keys: Debounce::default(),
            sent: None,
            last_poll: None,
            started: 0,
            lights: Lights::default(),
            repaint: false,
        }
    }

    pub fn lights(&self) -> &Lights {
        &self.lights
    }

    pub fn online(&self) -> bool {
        self.phase == Phase::Online
    }

    fn reset(&mut self) {
        self.phase = Phase::Start;
        self.step = Step::Idle;
        self.retried = false;
        let battery = self.lights.battery;
        self.lights = Lights::default();
        self.lights.battery = battery;
        self.repaint = true;
        self.sent = None;
    }

    fn begin(&mut self, now: u32) -> Result<(), Error> {
        if self.last_poll == Some(now) {
            return Ok(());
        }
        if self
            .last_poll
            .is_some_and(|t| now.wrapping_sub(t) >= dygma_protocol::FAST_DISCONNECT_MS / 2)
            || (!self.online() && now.wrapping_sub(self.started) >= 300)
        {
            self.reset();
        }
        self.repaint |= self.lights.tick(now, self.side, self.keys.stable);
        self.last_poll = Some(now);
        if self.online() && self.sent.is_some_and(|rows| rows != self.keys.stable) {
            self.prepare(Step::Request(Outgoing::Keys(self.keys.stable)))
        } else {
            self.prepare(Step::Status)
        }
    }

    fn prepare(&mut self, next: Step) -> Result<(), Error> {
        self.step = next;
        match next {
            Step::Request(_) => self.frame[..2].copy_from_slice(&[2, 1]),
            Step::Read => self.frame[..2].copy_from_slice(&[2, 2]),
            Step::Data(out) => {
                let (command, payload): (_, &[u8]) = match &out {
                    Outgoing::Probe => (1, &[]),
                    Outgoing::Connect => (2, dygma_protocol::FAST_WIRED),
                    Outgoing::Keys(rows) => (HAS_KEYS, rows),
                };
                let device = match self.side {
                    Side::Left => 1,
                    Side::Right => 2,
                };
                let slot = Packet {
                    device,
                    command,
                    payload,
                    more: false,
                }
                .to_spi_slot()?;
                self.frame[..2].copy_from_slice(&[34, 3]);
                self.frame[2..].copy_from_slice(&slot);
            }
            Step::Reply => self.frame.fill(255),
            _ => self.frame[..2].fill(255),
        }
        Ok(())
    }

    fn reply(&mut self) -> Result<Step, Error> {
        let [34, 3, ref slot @ ..] = self.frame else {
            return Err(Error::InvalidLength);
        };
        let packet = Packet::from_spi_slot(slot)?;
        if packet.device != 5 {
            return Err(Error::UnexpectedDevice);
        }
        match (packet.command, packet.payload) {
            (1, []) => return Ok(Step::Request(Outgoing::Connect)),
            (2, []) if self.phase == Phase::Ack => self.phase = Phase::Online,
            _ if self.online() => {
                self.repaint |= self.lights.accept(packet)?;
            }
            _ => return Err(Error::UnexpectedCommand),
        }
        Ok(Step::Idle)
    }

    fn complete(&mut self) -> Result<(), Error> {
        let header = [self.frame[0], self.frame[1]];
        let next = match self.step {
            Step::Status | Step::Fresh | Step::Request(_) | Step::Read
                if !matches!(header, [2, 0x80 | 0x82 | 0x83 | 0x85]) =>
            {
                return Err(Error::UnexpectedCommand);
            }
            Step::Status if self.phase == Phase::Start => Step::Request(Outgoing::Probe),
            Step::Status if self.online() && self.sent != Some(self.keys.stable) => {
                Step::Request(Outgoing::Keys(self.keys.stable))
            }
            Step::Status => Step::Fresh,
            Step::Request(out) => Step::Grant(out),
            Step::Grant(out) if header == [2, 0x80] => Step::Data(out),
            Step::Data(out) if header == [2, 0x80] => Step::Confirm(out),
            Step::Confirm(out) if matches!(header, [2, 0x80 | 0x83]) => match out {
                Outgoing::Probe => {
                    self.started = self.last_poll.unwrap();
                    self.phase = Phase::Probe;
                    Step::Idle
                }
                Outgoing::Connect => {
                    self.phase = Phase::Ack;
                    self.sent = None;
                    Step::Idle
                }
                Outgoing::Keys(rows) => {
                    self.sent = Some(rows);
                    Step::Fresh
                }
            },
            Step::Fresh if header == [2, 0x85] => Step::Read,
            Step::Fresh => Step::Idle,
            Step::Read => Step::Reply,
            Step::Reply => self.reply()?,
            _ => return Err(Error::UnexpectedCommand),
        };
        self.prepare(next)
    }

    fn advance(
        &mut self,
        exchange: impl FnOnce(&mut [u8]) -> Result<bool, Error>,
    ) -> Result<bool, Error> {
        let len = match self.step {
            Step::Idle => return Ok(true),
            Step::Data(_) | Step::Reply => self.frame.len(),
            _ => 2,
        };
        let result = exchange(&mut self.frame[..len]).and_then(|done| {
            if done {
                if !self.retried && self.frame[..len].iter().all(|&byte| byte == 255) {
                    self.retried = true;
                    self.prepare(self.step)?;
                    return Ok(false);
                }
                self.retried = false;
                self.complete()?;
            }
            Ok(matches!(self.step, Step::Idle))
        });
        if result.is_err() {
            self.reset();
        }
        result
    }

    pub fn scan(&mut self, spi: &mut impl Spi, now_ms: u32, rows: [u8; ROWS]) -> Result<(), Error> {
        self.keys.scan(now_ms, rows);
        self.begin(now_ms)?;
        while !self.advance(|bytes| spi.exchange(bytes).map(|_| true))? {}
        Ok(())
    }
}
