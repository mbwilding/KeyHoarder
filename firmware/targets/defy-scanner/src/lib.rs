#![no_std]
#![deny(unsafe_code)]

use dygma_protocol::spi::{WIRED_NEURON, WIRELESS_NEURON};
use dygma_protocol::{Error, HAS_KEYS, Packet, ROWS, SLOT_SIZE, Side, rf};

#[cfg(any(test, all(target_arch = "arm", target_os = "none")))]
#[path = "../../../boards/defy-half/mod.rs"]
mod board;
const LIGHTING: bool = keyboards::BOARD.features.lighting;
mod lights;
mod status;
pub use status::{Battery, BluetoothSlot, Status};
pub mod coprocessor;
pub mod matrix;
#[cfg(any(not(target_os = "none"), feature = "pairing-store"))]
pub mod pairing;
pub mod power;
pub mod radio;
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub use board::{Board, StartupError};
pub use lights::Lights;

pub trait Spi {
    /// One chip select assertion, replacing the transmitted bytes with the reply.
    fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error>;
}

const RF_SETTLE_MS: u8 = 3;
// In the paired scheduler an RF report takes one more tick to reach USB.
const CABLE_SETTLE_MS: u8 = RF_SETTLE_MS + 1;
type Debounce = split_matrix::debounce::PerKey<ROWS, 5>;
const KEY_RESERVE_MS: u32 = 2;
const HANDSHAKE_MS: u32 = 300;
const BUSY_RETRIES: u8 = 16;
const VERSION: [u8; 4] = keyboards::component_version(keyboards::VERSION_PARTS).to_le_bytes();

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
    Version,
    Level([u8; 3]),
    Status([u8; 1]),
}

impl Outgoing {
    fn packet(&self, device: u8) -> Packet<'_> {
        let (command, payload): (_, &[u8]) = match self {
            Self::Probe => (1, &[]),
            Self::Connect if device <= 2 => (2, dygma_protocol::FAST_WIRED),
            Self::Connect => (2, &[]),
            Self::Keys(rows) => (HAS_KEYS, rows),
            Self::Version => (6, &VERSION),
            Self::Level(value) => (40, value),
            Self::Status(value) => (41, value),
        };
        Packet {
            device,
            command,
            payload,
            more: false,
        }
    }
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
    #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
    dock_probe: bool,
    #[cfg(any(test, feature = "mixed-budget"))]
    radio_unavailable: bool,
    #[cfg(feature = "keys-only")]
    quiet: bool,
    step: Step,
    retries: u8,
    frame: [u8; 2 + SLOT_SIZE],
    side: Side,
    address: Option<rf::Address>,
    #[cfg(any(not(target_os = "none"), feature = "pairing-store"))]
    pairing_received: bool,
    phase: Phase,
    keys: Debounce,
    sent: Option<[u8; ROWS]>,
    handover_held: [u8; ROWS],
    last_poll: Option<u32>,
    started: u32,
    monitor: power::Monitor,
    pending_level: Option<[u8; 3]>,
    pending_status: Option<u8>,
    pending_version: bool,
    lights: Lights,
    repaint: bool,
}

impl Half {
    #[cfg_attr(all(feature = "layout", not(feature = "dock-budget")), inline)]
    #[cfg_attr(feature = "dock-budget", inline(always))]
    pub fn new(side: Side) -> Self {
        Self {
            #[cfg(any(test, feature = "mixed-budget"))]
            radio_unavailable: false,
            #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
            dock_probe: false,
            #[cfg(feature = "keys-only")]
            quiet: false,
            side,
            address: None,
            #[cfg(any(not(target_os = "none"), feature = "pairing-store"))]
            pairing_received: false,
            step: Step::Idle,
            retries: 0,
            frame: [255; 2 + SLOT_SIZE],
            phase: Phase::Start,
            keys: Debounce::default(),
            sent: None,
            handover_held: [0; ROWS],
            last_poll: None,
            started: 0,
            monitor: power::Monitor::default(),
            pending_level: None,
            pending_status: None,
            pending_version: false,
            lights: Lights::default(),
            repaint: false,
        }
    }

    pub fn lights(&self) -> &Lights {
        &self.lights
    }

    /// The first four bytes of the stock pairing sector, supplied by the board.
    pub fn with_stored_address(side: Side, bytes: [u8; 4]) -> Self {
        Self {
            address: rf::Address::new(u32::from_le_bytes(bytes)),
            ..Self::new(side)
        }
    }

    pub fn rf_address(&self) -> Option<rf::Address> {
        self.address
    }

    pub fn online(&self) -> bool {
        self.phase == Phase::Online
    }

    #[cfg_attr(feature = "layout", inline)]
    fn restart_link(&mut self) {
        #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
        {
            self.dock_probe = false;
        }
        #[cfg(feature = "keys-only")]
        {
            self.quiet = false;
        }
        #[cfg(any(not(target_os = "none"), feature = "pairing-store"))]
        {
            self.pairing_received = false;
        }
        self.phase = Phase::Start;
        self.step = Step::Idle;
        self.sent = None;
    }

    #[cfg_attr(feature = "layout", inline)]
    fn reset(&mut self) {
        self.restart_link();
        let battery = self.lights.battery;
        self.lights = Lights::default();
        self.lights.battery = battery;
        self.repaint = true;
    }

    fn begin(&mut self, now: u32) -> Result<(), Error> {
        if self.last_poll == Some(now) {
            return Ok(());
        }
        if self
            .last_poll
            .is_some_and(|t| now.wrapping_sub(t) >= dygma_protocol::FAST_DISCONNECT_MS / 2)
            || (!self.online() && now.wrapping_sub(self.started) >= HANDSHAKE_MS)
        {
            self.reset();
            self.started = now;
        }
        self.repaint |= self.lights.tick(now, self.side, self.keys.stable);
        self.last_poll = Some(now);
        self.retries = 0;
        if self.sent.is_some()
            && let Some(out) = self
                .report()
                .or_else(|| (self.online() && self.pending_version).then_some(Outgoing::Version))
            && (matches!(out, Outgoing::Keys(_)) || !self.key_due(now))
        {
            self.prepare(Step::Request(out))
        } else {
            self.prepare(Step::Status)
        }
    }

    fn key_due(&self, now: u32) -> bool {
        self.keys
            .settles_in_ms(now)
            .is_some_and(|ms| ms <= KEY_RESERVE_MS)
    }

    fn report(&self) -> Option<Outgoing> {
        if !self.online() {
            None
        } else if self.sent != Some(self.keys.stable) {
            Some(Outgoing::Keys(self.keys.stable))
        } else if let Some(level) = self.pending_level {
            Some(Outgoing::Level(level))
        } else {
            self.pending_status.map(|value| Outgoing::Status([value]))
        }
    }

    fn prepare(&mut self, next: Step) -> Result<(), Error> {
        self.step = next;
        match next {
            Step::Request(_) => self.frame[..2].copy_from_slice(&[2, 1]),
            Step::Read => self.frame[..2].copy_from_slice(&[2, 2]),
            Step::Data(out) => {
                let device = if self.side == Side::Left { 1 } else { 2 };
                let slot = out.packet(device).to_spi_slot()?;
                self.frame[..2].copy_from_slice(&[34, 3]);
                self.frame[2..].copy_from_slice(&slot);
            }
            Step::Reply => self.frame.fill(255),
            _ => self.frame[..2].fill(255),
        }
        Ok(())
    }

    #[cfg_attr(all(feature = "layout", not(feature = "keys-only")), inline(never))]
    fn reply(&mut self) -> Result<Step, Error> {
        let [34, 3, slot @ ..] = self.frame else {
            return Err(Error::InvalidLength);
        };
        let packet = Packet::from_spi_slot(&slot)?;
        #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
        if packet.device == 8
            && packet.command == 1
            && packet.payload.is_empty()
            && !packet.more
            && !self.online()
            && self.address.is_some()
        {
            self.dock_probe = true;
            return Ok(Step::Idle);
        }
        if !matches!(packet.device, WIRELESS_NEURON | WIRED_NEURON) {
            return Err(Error::UnexpectedDevice);
        }
        if packet.device == WIRELESS_NEURON && packet.command == rf::RF_ADDRESS && self.online() {
            let bytes = packet
                .payload
                .try_into()
                .map_err(|_| Error::InvalidLength)?;
            if let Some(address) = rf::Address::new(u32::from_le_bytes(bytes)) {
                self.address = Some(address);
                #[cfg(any(not(target_os = "none"), feature = "pairing-store"))]
                {
                    self.pairing_received = true;
                }
            }
            return Ok(Step::Idle);
        }
        self.command(packet)
    }

    fn command(&mut self, packet: Packet<'_>) -> Result<Step, Error> {
        match (packet.command, packet.payload) {
            (1, []) => return Ok(Step::Request(Outgoing::Connect)),
            (2, []) if self.phase == Phase::Ack => {
                self.phase = Phase::Online;
                self.pending_status = self.monitor.status();
                self.pending_level = self.monitor.report();
            }
            (40, _) if self.online() => {
                self.pending_level = self.monitor.report().or(self.pending_level)
            }
            (41, _) if self.online() => {
                self.pending_status = self.monitor.status().or(self.pending_status)
            }
            _ if self.online() => {
                self.repaint |= self.lights.accept(packet)?;
            }
            _ => return Err(Error::UnexpectedCommand),
        }
        Ok(Step::Idle)
    }

    fn confirm(&mut self, out: Outgoing) -> Step {
        match out {
            Outgoing::Probe => {
                self.phase = Phase::Probe;
                Step::Idle
            }
            Outgoing::Connect => {
                self.phase = Phase::Ack;
                self.sent = None;
                self.pending_version = true;
                Step::Idle
            }
            Outgoing::Version => {
                self.pending_version = false;
                Step::Fresh
            }
            Outgoing::Keys(rows) => {
                self.sent = Some(rows);
                Step::Fresh
            }
            Outgoing::Level(value) => {
                self.pending_level.take_if(|n| *n == value);
                Step::Fresh
            }
            Outgoing::Status([value]) => {
                self.pending_status.take_if(|n| *n == value);
                Step::Fresh
            }
        }
    }

    fn complete(&mut self) -> Result<(), Error> {
        let header = [self.frame[0], self.frame[1]];
        #[cfg(feature = "keys-only")]
        {
            self.quiet = self.online() && matches!(self.step, Step::Fresh) && header == [2, 0x82];
        }
        let next = match self.step {
            Step::Status | Step::Fresh | Step::Request(_) | Step::Read
                if !matches!(header, [2, 0x80 | 0x82 | 0x83 | 0x85]) =>
            {
                return Err(Error::UnexpectedCommand);
            }
            #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
            Step::Status if self.phase == Phase::Start && header == [2, 0x85] => Step::Read,
            Step::Status if self.phase == Phase::Start => Step::Request(Outgoing::Probe),
            #[cfg(any(test, feature = "mixed-budget"))]
            Step::Status
                if self.online()
                    && self.sent.is_none()
                    && self.radio_unavailable
                    && self.keys.held_unsettled(self.last_poll.unwrap()) =>
            {
                Step::Fresh
            }
            Step::Status if self.online() && self.sent != Some(self.keys.stable) => {
                Step::Request(Outgoing::Keys(self.keys.stable))
            }
            Step::Status => Step::Fresh,
            Step::Request(out) => Step::Grant(out),
            Step::Grant(out) if header == [2, 0x80] => Step::Data(out),
            Step::Data(out) if header == [2, 0x80] => {
                if let Outgoing::Keys(rows) = out {
                    self.handover_held = rows;
                }
                Step::Confirm(out)
            }
            Step::Confirm(out) if matches!(header, [2, 0x80 | 0x83]) => self.confirm(out),
            Step::Fresh if header == [2, 0x85] => Step::Read,
            Step::Fresh => Step::Idle,
            Step::Read => Step::Reply,
            Step::Reply => self.reply()?,
            _ => return Err(Error::UnexpectedCommand),
        };
        self.prepare(next)
    }

    #[cfg_attr(feature = "layout", inline(never))]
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
                if self.retries < BUSY_RETRIES && self.frame[..len].iter().all(|&byte| byte == 255)
                {
                    self.retries += 1;
                    self.prepare(self.step)?;
                    return Ok(false);
                }
                self.complete()?;
            }
            Ok(matches!(self.step, Step::Idle))
        });
        if result.is_err() {
            // Keep the last lighting through one handshake. Retries cannot extend it.
            if self.online() {
                self.started = self.last_poll.unwrap();
            }
            self.restart_link();
        }
        result
    }

    fn scan_cable(&mut self, now_ms: u32, rows: [u8; ROWS]) {
        self.keys.scan_with(now_ms, rows, CABLE_SETTLE_MS);
    }

    pub fn scan(&mut self, spi: &mut impl Spi, now_ms: u32, rows: [u8; ROWS]) -> Result<(), Error> {
        self.scan_cable(now_ms, rows);
        self.begin(now_ms)?;
        while !self.advance(|bytes| spi.exchange(bytes).map(|_| true))? {}
        Ok(())
    }
}

#[cfg(any(not(target_os = "none"), feature = "dock-replay"))]
pub mod dock;
