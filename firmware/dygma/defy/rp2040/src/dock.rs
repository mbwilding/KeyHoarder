//! Scanner endpoint for the offline Bluetooth relay replay.
use super::{
    Half, Outgoing, Step,
    radio::{DATA_READY, PIPE_DOWN, PIPE_UP, check_pipe},
};
use crate::coprocessor::{Frame, MAX_PAYLOAD, RESTARTED, Startup, StartupState};
use dygma_protocol::{Error, Packet, ROWS, SLOT_SIZE, Side};
use dygma_protocol::{
    MAX_RF_SIZE,
    rf::{self, Address, Receive},
};

pub struct Peer {
    pub half: Half,
    pending: Option<Outgoing>,
    last_keys: Option<u32>,
    repeat_release: bool,
}

impl Peer {
    #[inline(always)]
    pub fn new(side: Side) -> Self {
        Self {
            half: Half::new(side),
            pending: None,
            last_keys: None,
            repeat_release: false,
        }
    }

    fn device(&self) -> u8 {
        dock_device(self.half.side)
    }

    pub fn receive(&mut self, slot: &[u8; SLOT_SIZE]) -> Result<(), Error> {
        let packet = Packet::from_spi_slot(slot)?;
        if packet.device != self.device() && packet.device != 8 {
            return Err(Error::UnexpectedDevice);
        }
        self.handle(packet)
    }

    pub fn receive_rf(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let (packet, tail) = Packet::from_rf(bytes)?;
        if !tail.is_empty() {
            return Err(Error::InvalidLength);
        }
        if packet.device != rf::NEURON {
            return Err(Error::UnexpectedDevice);
        }
        self.handle(packet)
    }

    fn handle(&mut self, packet: Packet<'_>) -> Result<(), Error> {
        if let Step::Request(out) = self.half.command(packet)? {
            self.pending = Some(out);
        }
        Ok(())
    }

    pub fn scan(&mut self, now: u32, rows: [u8; ROWS]) -> Option<[u8; SLOT_SIZE]> {
        self.half.scan_cable(now, rows);
        self.half.repaint |= self
            .half
            .lights
            .tick(now, self.half.side, self.half.keys.stable);
        let refresh = self.refresh_in_ms(now) == Some(0);
        let next = self
            .pending
            .or_else(|| self.half.report())
            .or_else(|| refresh.then_some(Outgoing::Keys(self.half.keys.stable)))?;
        self.pending = Some(next);
        next.packet(self.device()).to_spi_slot().ok()
    }

    fn refresh_in_ms(&self, now: u32) -> Option<u32> {
        if !self.half.online() || self.pending.is_some() {
            return None;
        }
        let interval = if self.repeat_release {
            3
        } else if self.half.keys.stable != [0; ROWS] {
            dygma_protocol::FAST_DISCONNECT_MS / 3
        } else {
            250
        };
        Some(interval.saturating_sub(now.wrapping_sub(self.last_keys?)))
    }

    pub fn accepted(&mut self, now: u32) {
        if let Some(out) = self.pending.take() {
            if let Outgoing::Keys(rows) = out {
                self.repeat_release =
                    rows == [0; ROWS] && self.half.sent.is_some_and(|last| last != rows);
                self.last_keys = Some(now);
            }
            self.half.confirm(out);
        }
    }
}

fn dock_device(side: Side) -> u8 {
    if side == Side::Left { 9 } else { 10 }
}

enum Remote {
    Offline,
    Connected,
    Readable,
}

enum Join {
    Probe,
    Waiting(u32),
    Confirm,
    Online,
}

#[derive(Clone, Copy)]
enum Operation {
    Read,
    Probe,
    Confirm,
    Data,
    CancelledRead,
    CancelledWrite,
}

/// The link is down or its send queue is full. Stock sends the same bytes again.
const NOT_SENT: u16 = 0x107;
const RESEND_MS: u32 = 20;
const RESENDS: u8 = 10;

pub struct RelayRadio {
    join: Join,
    release_pending: bool,
    refused: Option<(u32, Operation)>,
    resends: u8,
    outgoing: ([u8; MAX_RF_SIZE], u8),
    pending: Option<(u32, Operation)>,
    timeout_ms: u32,
    quiet_ms: u32,
    fault: Option<StartupState>,
    input: heapless::Deque<u8, { MAX_RF_SIZE - 1 + MAX_PAYLOAD }>,
    state: Remote,
    setup: Startup,
    remote: Side,
}

impl RelayRadio {
    #[inline(always)]
    pub fn from_probe(
        local: Side,
        address: Address,
        probe: &[u8; SLOT_SIZE],
        now_ms: u32,
        quiet_ms: u32,
        timeout_ms: u32,
    ) -> Result<Self, Error> {
        let packet = Packet::from_spi_slot(probe)?;
        if packet.device != 8 {
            return Err(Error::UnexpectedDevice);
        }
        if packet.command != 1 || !packet.payload.is_empty() {
            return Err(Error::UnexpectedCommand);
        }
        let remote = match local {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        };
        Ok(Self {
            pending: None,
            timeout_ms,
            quiet_ms,
            fault: None,
            input: heapless::Deque::new(),
            state: Remote::Offline,
            join: Join::Probe,
            release_pending: false,
            refused: None,
            resends: 0,
            outgoing: ([0; MAX_RF_SIZE], 0),
            setup: Startup::for_radio(now_ms, quiet_ms, timeout_ms, remote, address),
            remote,
        })
    }

    pub fn advance(&mut self, now_ms: u32, send: impl FnOnce(Frame<'_>) -> bool) -> StartupState {
        if let Some(status) = self.poll_pending(now_ms) {
            return status;
        }
        self.setup.advance(now_ms, |mut frame| {
            if frame.command == 0x13 {
                frame.payload = &[1];
            }
            send(frame)
        })
    }

    fn poll_pending(&mut self, now: u32) -> Option<StartupState> {
        if let Some((sent, _)) = self.pending {
            let elapsed = now.wrapping_sub(sent);
            if elapsed < self.timeout_ms {
                return Some(StartupState::WaitMs(self.timeout_ms - elapsed));
            }
            self.pending = None;
            self.disconnect();
            self.fault = Some(StartupState::TimedOut);
        }
        self.fault
    }

    pub fn accept(&mut self, now_ms: u32, reply: Frame<'_>) -> Result<(), Error> {
        self.poll_pending(now_ms);
        if self.fault.is_some() && reply.command != RESTARTED {
            return Err(Error::UnexpectedCommand);
        }
        if self.configured_pipe().is_some()
            && matches!(reply.command, PIPE_UP | PIPE_DOWN | DATA_READY)
        {
            check_pipe(self.remote, reply.payload)?;
            match reply.command {
                PIPE_UP if matches!(self.state, Remote::Offline) => self.state = Remote::Connected,
                PIPE_UP => (),
                PIPE_DOWN => self.disconnect(),
                DATA_READY if !matches!(self.state, Remote::Offline) => {
                    self.state = Remote::Readable
                }
                _ => return Err(Error::UnexpectedCommand),
            }
            return Ok(());
        }
        if let Some((_, op)) = self.pending {
            if reply.command == 0x8002 {
                let status =
                    u16::from_le_bytes(reply.payload.try_into().map_err(|_| Error::InvalidLength)?);
                if status == 2 {
                    return Ok(());
                }
                if status == 0 && matches!(op, Operation::Read | Operation::CancelledRead) {
                    return Err(Error::UnexpectedCommand);
                }
                self.pending = None;
                if status == NOT_SENT {
                    if matches!(op, Operation::Probe | Operation::Confirm | Operation::Data) {
                        self.refuse(now_ms, op);
                    }
                } else if status != 0 {
                    self.disconnect();
                    self.fault = Some(StartupState::Rejected(status));
                } else {
                    self.resends = 0;
                    match op {
                        Operation::Probe => self.join = Join::Waiting(now_ms),
                        Operation::Confirm => self.join = Join::Online,
                        _ => (),
                    }
                }
                return Ok(());
            }
            if matches!(op, Operation::Read | Operation::CancelledRead)
                && matches!(reply.command, 0x801f | 0x8211)
            {
                let data = reply.received(self.remote)?;
                self.pending = None;
                if matches!(op, Operation::Read) {
                    self.input.extend(data.iter().copied());
                }
                return Ok(());
            }
        }
        let restart = reply.command == RESTARTED;
        self.setup.accept(now_ms, reply)?;
        if restart {
            self.fault = None;
            self.pending = None;
            self.disconnect();
        }
        Ok(())
    }

    fn refuse(&mut self, now: u32, op: Operation) {
        if self.resends < RESENDS {
            self.resends += 1;
            self.refused = Some((now, op));
        } else {
            self.rejoin();
        }
    }

    /// Drop the packet and join the other half again on the open pipe.
    fn rejoin(&mut self) {
        self.disconnect();
        self.state = Remote::Connected;
    }

    pub fn resend(&mut self, now: u32, send: impl FnOnce(Frame<'_>) -> bool) -> bool {
        let Some((since, op)) = self.refused else {
            return false;
        };
        if self.pending.is_some() || now.wrapping_sub(since) < RESEND_MS {
            return false;
        }
        let (bytes, len) = &self.outgoing;
        let sent = send(Self::write_frame(self.remote, &bytes[..usize::from(*len)]));
        if sent {
            self.refused = None;
            self.pending = Some((now, op));
        }
        sent
    }

    fn write_frame(remote: Side, payload: &[u8]) -> Frame<'_> {
        Frame {
            command: if remote == Side::Left { 0x17 } else { 0x18 },
            payload,
        }
    }

    fn disconnect(&mut self) {
        self.refused = None;
        self.resends = 0;
        self.release_pending |= matches!(self.join, Join::Online | Join::Confirm);
        self.state = Remote::Offline;
        self.join = Join::Probe;
        self.pending = self.pending.map(|(sent, op)| {
            let cancelled = match op {
                Operation::Read | Operation::CancelledRead => Operation::CancelledRead,
                _ => Operation::CancelledWrite,
            };
            (sent, cancelled)
        });
        self.input.clear();
    }

    pub fn online(&self) -> bool {
        matches!(self.join, Join::Online)
    }

    fn write(
        &mut self,
        now: u32,
        op: Operation,
        packet: Packet<'_>,
        enqueue: impl FnOnce(Frame<'_>) -> bool,
    ) -> Result<bool, Error> {
        if self.pending.is_some() || self.refused.is_some() || self.fault.is_some() {
            return Ok(false);
        }
        let payload = packet.write_rf(&mut self.outgoing.0)?;
        self.outgoing.1 = payload.len() as u8;
        if !enqueue(Self::write_frame(self.remote, payload)) {
            return Ok(false);
        }
        self.pending = Some((now, op));
        Ok(true)
    }

    pub fn wake_in_ms(&self, now: u32) -> Option<u32> {
        if let Some((sent, _)) = self.pending {
            return Some(self.timeout_ms.saturating_sub(now.wrapping_sub(sent)));
        }
        if matches!(self.state, Remote::Offline) {
            return self.setup.wake_in_ms(now);
        }
        if let Some((since, _)) = self.refused {
            return Some(RESEND_MS.saturating_sub(now.wrapping_sub(since)));
        }
        if self.release_pending {
            return None;
        }
        match self.join {
            Join::Probe | Join::Confirm => Some(0),
            Join::Waiting(sent) => Some(100u32.saturating_sub(now.wrapping_sub(sent))),
            Join::Online => None,
        }
    }

    pub fn handshake(&mut self, now: u32, enqueue: impl FnOnce(Frame<'_>) -> bool) -> bool {
        if matches!(self.state, Remote::Offline)
            || self.wake_in_ms(now) != Some(0)
            || self.pending.is_some()
        {
            return false;
        }
        let command = match self.join {
            Join::Online => return false,
            Join::Confirm => 2,
            _ => 1,
        };
        let packet = Packet {
            command,
            device: rf::NEURON,
            more: false,
            payload: &[],
        };
        self.write(
            now,
            if command == 1 {
                Operation::Probe
            } else {
                Operation::Confirm
            },
            packet,
            enqueue,
        )
        .unwrap_or(false)
    }

    fn release_slot(remote: Side) -> Result<[u8; SLOT_SIZE], Error> {
        Packet {
            command: 3,
            device: dock_device(remote),
            payload: &[],
            more: false,
        }
        .to_spi_slot()
    }

    pub fn forward(
        &mut self,
        send: impl FnOnce([u8; SLOT_SIZE]) -> bool,
    ) -> Result<Receive, Error> {
        if self.release_pending {
            if !send(Self::release_slot(self.remote)?) {
                return Ok(Receive::Blocked);
            }
            self.release_pending = false;
            // A pipe event consumes no bytes from the RF buffer.
            return Ok(Receive::Accepted(0));
        }
        if matches!(
            self.pending.or(self.refused),
            Some((_, Operation::Probe | Operation::Confirm))
        ) {
            return Ok(Receive::Blocked);
        }
        let (head, tail) = self.input.as_slices();
        let mut result = Ok(());
        let received = rf::receive(head, tail, self.input.capacity(), |mut packet| {
            if packet.device != rf::side_device(self.remote) {
                result = Err(Error::UnexpectedDevice);
                return true;
            }
            if packet.command == 1 && packet.payload.is_empty() {
                if matches!(self.join, Join::Online | Join::Confirm) {
                    match Self::release_slot(self.remote) {
                        Ok(slot) => {
                            if !send(slot) {
                                return false;
                            }
                        }
                        Err(error) => {
                            result = Err(error);
                            return true;
                        }
                    }
                }
                self.join = Join::Probe;
                return true;
            }
            if matches!(self.join, Join::Confirm) {
                return false;
            }
            if packet.command == 2 {
                if !matches!(self.join, Join::Waiting(_) | Join::Online)
                    || (!packet.payload.is_empty()
                        && rf::Handover::decode(packet.payload).is_none())
                {
                    result = Err(Error::UnexpectedCommand);
                    return true;
                }
                packet.payload = &[];
            } else if packet.command == 1 || !matches!(self.join, Join::Online) {
                result = Err(Error::UnexpectedCommand);
                return true;
            }
            packet.device = dock_device(self.remote);
            match packet.to_spi_slot() {
                Ok(slot) => {
                    let sent = send(slot);
                    if sent && packet.command == 2 {
                        self.join = Join::Confirm;
                    }
                    sent
                }
                Err(error) => {
                    result = Err(error);
                    true
                }
            }
        });
        for _ in 0..received.consumed() {
            self.input.pop_front();
        }
        result.map(|_| received)
    }

    pub fn send_remote(
        &mut self,
        now: u32,
        slot: &[u8; SLOT_SIZE],
        enqueue: impl FnOnce(Frame<'_>) -> bool,
    ) -> Result<bool, Error> {
        let mut packet = Packet::from_spi_slot(slot)?;
        let device = dock_device(self.remote);
        if packet.device != 8 && packet.device != device {
            return Err(Error::UnexpectedDevice);
        }
        if !self.online() {
            return Ok(false);
        }
        if packet.command == 2 && packet.payload.is_empty() {
            return Ok(true);
        }
        packet.device = rf::NEURON;
        self.write(now, Operation::Data, packet, enqueue)
    }

    pub fn request_read(&mut self, now: u32, send: impl FnOnce(Frame<'static>) -> bool) -> bool {
        if matches!(self.state, Remote::Readable)
            && self.configured_pipe().is_some()
            && self.pending.is_none()
            && self.input.len() < MAX_RF_SIZE
            && send(Frame::read_pipe(self.remote))
        {
            self.state = Remote::Connected;
            self.pending = Some((now, Operation::Read));
            return true;
        }
        false
    }

    pub fn configured_pipe(&self) -> Option<Side> {
        if self.fault.is_some() {
            return None;
        }
        self.setup.complete().map(|_| self.remote)
    }
}

#[cfg(all(feature = "dock-budget", target_os = "none"))]
pub struct Storage {
    pub(crate) scanner: core::mem::MaybeUninit<Option<Scanner>>,
    #[cfg(feature = "mixed-budget")]
    pub(crate) half: core::mem::MaybeUninit<Half>,
}

#[cfg(all(feature = "dock-budget", target_os = "none"))]
impl Storage {
    pub const EMPTY: Self = Self {
        scanner: core::mem::MaybeUninit::uninit(),
        #[cfg(feature = "mixed-budget")]
        half: core::mem::MaybeUninit::uninit(),
    };
}

pub struct Scanner {
    pub(crate) local: Peer,
    radio: RelayRadio,
    remote_first: bool,
}

impl Scanner {
    #[inline(always)]
    pub fn from_probe(
        side: Side,
        address: Address,
        probe: &[u8; SLOT_SIZE],
        now: u32,
        quiet_ms: u32,
        timeout_ms: u32,
    ) -> Result<Self, Error> {
        let radio = RelayRadio::from_probe(side, address, probe, now, quiet_ms, timeout_ms)?;
        let local = Peer {
            pending: Some(Outgoing::Connect),
            ..Peer::new(side)
        };
        Ok(Self {
            local,
            radio,
            remote_first: false,
        })
    }

    #[cfg(all(
        feature = "dock-budget",
        any(test, target_os = "none"),
        feature = "mixed-budget"
    ))]
    pub(crate) fn change_role(&mut self) {
        self.radio.setup.reset_radio();
    }

    pub(crate) fn restarted(&self) -> bool {
        self.radio.setup.outcome() == Some(StartupState::Restarted)
    }

    pub(crate) fn reconfigure(&mut self, now: u32) {
        let r = &mut self.radio;
        if let Some((side, address)) = r.setup.radio {
            r.setup = Startup::for_radio(now, r.quiet_ms, r.timeout_ms, side, address);
        }
    }

    /// Close the remote pipe and open it again after a pause. The local half stays docked.
    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(crate) fn recover_radio(&mut self, now: u32) {
        const PAUSE_MS: u32 = 250;
        let r = &mut self.radio;
        r.disconnect();
        r.pending = None;
        r.fault = None;
        if let Some((side, address)) = r.setup.radio {
            r.setup = Startup::for_radio(now, PAUSE_MS, r.timeout_ms, side, address);
            r.setup.reset_radio();
        }
        self.local.half.clear_battery();
    }

    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(crate) fn radio_configured(&self) -> bool {
        self.radio.configured_pipe().is_some()
    }

    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(crate) fn radio_resetting(&self) -> bool {
        self.radio.setup.resetting()
    }

    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(crate) fn radio_quiet(&self, now: u32) -> bool {
        self.radio.setup.quiet(now)
    }

    /// Joined, radio open, remote pipe up and remote half online, from bit 0.
    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(crate) fn progress(&self) -> u32 {
        u32::from(self.local.half.online())
            | u32::from(self.radio_configured()) << 1
            | u32::from(!matches!(self.radio.state, Remote::Offline)) << 2
            | u32::from(self.radio.online()) << 3
    }

    pub(crate) fn unsent(&mut self, since: u32) {
        let Some((sent, op)) = self.radio.pending else {
            return;
        };
        if sent != since {
            return;
        }
        self.radio.pending = None;
        match op {
            Operation::Read => self.radio.state = Remote::Readable,
            Operation::Data => self.radio.rejoin(),
            Operation::Probe
            | Operation::Confirm
            | Operation::CancelledRead
            | Operation::CancelledWrite => (),
        }
    }

    pub(crate) fn timeout_ms(&self) -> u32 {
        self.radio.timeout_ms
    }

    pub fn accept_radio(&mut self, now: u32, frame: Frame<'_>) -> Result<(), Error> {
        if crate::radio::battery_frame(frame.command) {
            // Late and unlisted readings expire in the monitor. They say nothing about the link.
            let _ = self.local.half.battery_event(frame);
            return Ok(());
        }
        let restart = frame.command == RESTARTED;
        self.radio.accept(now, frame)?;
        if restart {
            self.local.half.clear_battery();
        }
        Ok(())
    }

    pub fn repaint(&mut self) -> Option<&crate::Lights> {
        let half = &mut self.local.half;
        core::mem::take(&mut half.repaint).then_some(&half.lights)
    }

    fn can_query(&self) -> bool {
        self.radio.configured_pipe().is_some()
            && self.radio.pending.is_none()
            && !matches!(self.radio.state, Remote::Readable)
    }

    /// Call only after reserving an outgoing coprocessor frame.
    pub fn battery_request(&mut self, now: u32) -> Option<Frame<'static>> {
        if !self.can_query() {
            return None;
        }
        self.local.half.battery_request(now)
    }

    pub fn receive_cable(
        &mut self,
        now: u32,
        slot: &[u8; SLOT_SIZE],
        send: impl FnOnce(Frame<'_>) -> bool,
    ) -> Result<bool, Error> {
        let packet = Packet::from_spi_slot(slot)?;
        if packet.device != self.local.device() && packet.device != 8 {
            // A half that left cannot take this. Holding it would block the local half.
            if matches!(self.radio.state, Remote::Offline)
                || matches!(self.radio.join, Join::Probe | Join::Waiting(_))
            {
                return Ok(true);
            }
            return self.radio.send_remote(now, slot, send);
        }
        if packet.device == 8 && self.radio.online() && !self.radio.send_remote(now, slot, send)? {
            return Ok(false);
        }
        self.local.handle(packet)?;
        Ok(true)
    }

    pub fn service_radio(
        &mut self,
        now: u32,
        mut send: impl FnMut(Frame<'_>) -> bool,
    ) -> StartupState {
        let state = self.radio.advance(now, &mut send);
        if state != StartupState::Ready {
            return state;
        }
        let mut blocked = false;
        let mut offer = |frame: Frame<'_>| {
            blocked = !send(frame);
            !blocked
        };
        if !self.radio.resend(now, &mut offer) && !self.radio.handshake(now, &mut offer) {
            self.radio.request_read(now, |frame| {
                !blocked && {
                    blocked = !send(frame);
                    !blocked
                }
            });
        }
        if blocked {
            StartupState::Blocked
        } else {
            StartupState::Ready
        }
    }

    /// Offer at most one slot. A blocked transfer waits for cable space.
    pub fn service_cable(
        &mut self,
        now: u32,
        rows: [u8; ROWS],
        mut send: impl FnMut([u8; SLOT_SIZE]) -> bool,
    ) -> Result<Receive, Error> {
        self.local.half.age_battery(now);
        let slot = self.local.scan(now, rows);
        if self.remote_first || slot.is_none() || self.radio.release_pending {
            let mut offered = false;
            let result = self.radio.forward(|packet| {
                offered = true;
                send(packet)
            })?;
            if result != Receive::Incomplete && (offered || result != Receive::Blocked) {
                if !matches!(result, Receive::Blocked) {
                    self.remote_first = false;
                }
                return Ok(result);
            }
        }
        if let Some(slot) = slot {
            if !send(slot) {
                return Ok(Receive::Blocked);
            }
            self.local.accepted(now);
            self.remote_first = true;
            return Ok(Receive::Accepted(0));
        }
        Ok(Receive::Incomplete)
    }

    pub fn wake_in_ms(&self, now: u32, radio_space: bool) -> Option<u32> {
        let radio = if radio_space
            || self.radio.pending.is_some()
            || self.radio.configured_pipe().is_none()
        {
            self.radio.wake_in_ms(now)
        } else {
            None
        };
        [
            (radio_space && self.can_query()).then(|| self.local.half.battery_wake_in_ms(now)),
            self.local.refresh_in_ms(now),
            self.local.half.keys.settles_in_ms(now),
            self.local.half.lights.wake_in_ms(now),
            radio,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Request,
    Grant,
    Data,
    Confirm,
    Poll,
    Status,
    Read,
    Reply,
}

const SIZE: usize = SLOT_SIZE + 2;

pub struct Cable {
    phase: Phase,
    bytes: [u8; SIZE],
    outgoing: Option<[u8; SLOT_SIZE]>,
    incoming: Option<[u8; SLOT_SIZE]>,
}

impl Default for Cable {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            bytes: [255; SIZE],
            outgoing: None,
            incoming: None,
        }
    }
}

impl Cable {
    #[cfg(any(not(target_os = "none"), feature = "dock-budget"))]
    pub fn interrupted(&mut self) {
        // A repeated matrix snapshot cannot create a second edge.
        if matches!(self.phase, Phase::Data | Phase::Confirm)
            && !self.outgoing.as_ref().is_some_and(|slot| {
                Packet::from_spi_slot(slot)
                    .and_then(|p| p.key_state())
                    .is_ok()
            })
        {
            self.outgoing = None;
        }
        self.prepare(Phase::Idle);
    }

    pub fn offer(&mut self, slot: [u8; SLOT_SIZE]) -> bool {
        if self.outgoing.is_some() {
            return false;
        }
        self.outgoing = Some(slot);
        true
    }

    pub fn receive(
        &mut self,
        accept: impl FnOnce(&[u8; SLOT_SIZE]) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        if let Some(slot) = &self.incoming
            && accept(slot)?
        {
            self.incoming = None;
        }
        Ok(())
    }

    fn prepare(&mut self, phase: Phase) {
        self.bytes.fill(255);
        match phase {
            Phase::Request => self.bytes[..2].copy_from_slice(&[2, 1]),
            Phase::Data => {
                self.bytes[..2].copy_from_slice(&[SIZE as u8, 3]);
                self.bytes[2..].copy_from_slice(self.outgoing.as_ref().unwrap());
            }
            Phase::Read => self.bytes[..2].copy_from_slice(&[2, 2]),
            _ => (),
        }
        self.phase = phase;
    }

    /// Continue the same transfer until the peripheral returns its response.
    pub fn advance(
        &mut self,
        exchange: impl FnOnce(&mut [u8]) -> Result<bool, Error>,
    ) -> Result<bool, Error> {
        if self.phase == Phase::Idle {
            self.prepare(if self.outgoing.is_some() {
                Phase::Request
            } else {
                Phase::Poll
            });
        }
        let len = if matches!(self.phase, Phase::Data | Phase::Reply) {
            SIZE
        } else {
            2
        };
        if !exchange(&mut self.bytes[..len])? {
            return Ok(false);
        }
        let next = match (&self.phase, [self.bytes[0], self.bytes[1]]) {
            (Phase::Request, [2, 0x80 | 0x82 | 0x83 | 0x85]) => Phase::Grant,
            (Phase::Grant, [2, 0x80]) => Phase::Data,
            (Phase::Data, [2, 0x80]) => Phase::Confirm,
            (Phase::Confirm, [2, 0x80 | 0x83]) => {
                self.outgoing = None;
                Phase::Status
            }
            (Phase::Poll, [2, 0x80 | 0x82 | 0x83 | 0x85]) => Phase::Status,
            (Phase::Status, [2, 0x85]) if self.incoming.is_none() => Phase::Read,
            (Phase::Status, [2, 0x80 | 0x82 | 0x83 | 0x85]) => Phase::Idle,
            (Phase::Read, [2, 0x85]) => Phase::Reply,
            (Phase::Reply, [n, 3]) if usize::from(n) == SIZE => {
                let slot = self.bytes[2..].try_into().unwrap();
                Packet::from_spi_slot(&slot)?;
                self.incoming = Some(slot);
                Phase::Idle
            }
            (Phase::Request | Phase::Grant | Phase::Poll | Phase::Status, [2, 0x84]) => Phase::Idle,
            _ => return Err(Error::UnexpectedCommand),
        };
        self.prepare(next);
        Ok(self.phase == Phase::Idle)
    }
}

#[cfg(all(test, feature = "dock-budget"))]
#[test]
fn interrupted_cable_only_retries_unsent_commands() {
    for phase in [
        Phase::Request,
        Phase::Grant,
        Phase::Data,
        Phase::Confirm,
        Phase::Poll,
        Phase::Status,
        Phase::Read,
        Phase::Reply,
    ] {
        let mut cable = Cable::default();
        let uncertain = matches!(phase, Phase::Data | Phase::Confirm);
        let read = matches!(phase, Phase::Read | Phase::Reply);
        if !read {
            cable.incoming = Some([7; SLOT_SIZE]);
        }
        assert!(cable.offer([3; SLOT_SIZE]));
        cable.prepare(phase);
        assert_eq!(
            cable.advance(|bytes| {
                bytes.fill(255);
                Ok(true)
            }),
            Err(Error::UnexpectedCommand)
        );
        cable.interrupted();
        assert_eq!(cable.incoming, (!read).then_some([7; SLOT_SIZE]));
        let mut reports = 0;
        for _ in 0..6 {
            if cable
                .advance(|bytes| {
                    if bytes.len() == SIZE {
                        assert_eq!(&bytes[2..], &[3; SLOT_SIZE]);
                        reports += 1;
                    }
                    bytes[..2].copy_from_slice(&[2, 0x80]);
                    Ok(true)
                })
                .unwrap()
            {
                break;
            }
        }
        assert!(cable.phase == Phase::Idle);
        assert_eq!(reports, usize::from(!uncertain));
        assert!(cable.outgoing.is_none());
    }
}
