//! Application frames on the Defy half's coprocessor link.
use crate::Half;
use dygma_protocol::{BATTERY_UNAVAILABLE, Error, MAX_RF_SIZE, Packet, Side, rf};

pub mod spi;

pub const MAX_FRAME: usize = 72;
const OVERHEAD: usize = 8;
const MARKER: &[u8; OVERHEAD] = b"DS\x01\x40\x08\x00\xe1\x75";
const WRITE_ACK: &[u8; 10] = b"DS\x02\x80\x0a\x00\x00\x00\x93\x0a";
pub(super) const MAX_PAYLOAD: usize = MAX_FRAME - OVERHEAD;
pub(super) const APP_STATUS: u16 = 1;
pub(super) const DEVICE_ADDRESS: u16 = 4;
pub(super) const RESTARTED: u16 = 0x4001;

#[derive(Debug, PartialEq)]
pub struct Frame<'a> {
    pub command: u16,
    pub payload: &'a [u8],
}

fn checksum(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x1021
            };
        }
    }
    crc
}

impl<'a> Frame<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<(Self, &'a [u8]), Error> {
        let [b'D', b'S', lo, hi, n, top, ..] = *bytes else {
            return Err(if bytes.len() < 6 {
                Error::Truncated
            } else {
                Error::InvalidDelimiter
            });
        };
        let len = usize::from(u16::from_le_bytes([n, top]));
        if !(OVERHEAD..=MAX_FRAME).contains(&len) {
            return Err(Error::InvalidLength);
        }
        let (frame, rest) = bytes.split_at_checked(len).ok_or(Error::Truncated)?;
        let (body, crc) = frame.split_at(len - 2);
        if checksum(body).to_le_bytes() != crc {
            return Err(Error::InvalidCrc);
        }
        Ok((
            Self {
                command: u16::from_le_bytes([lo, hi]),
                payload: &body[6..],
            },
            rest,
        ))
    }

    pub fn encode<'b>(&self, out: &'b mut [u8]) -> Result<&'b [u8], Error> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(Error::InvalidLength);
        }
        let n = self.payload.len() + OVERHEAD;
        let frame = out.get_mut(..n).ok_or(Error::Truncated)?;
        frame[..2].copy_from_slice(b"DS");
        frame[2..4].copy_from_slice(&self.command.to_le_bytes());
        frame[4..6].copy_from_slice(&(n as u16).to_le_bytes());
        frame[6..n - 2].copy_from_slice(self.payload);
        let crc = checksum(&frame[..n - 2]);
        frame[n - 2..].copy_from_slice(&crc.to_le_bytes());
        Ok(frame)
    }

    pub fn radio(
        side: Side,
        packet: Packet<'_>,
        buffer: &'a mut [u8; MAX_RF_SIZE],
    ) -> Result<Self, Error> {
        if packet.device != rf::side_device(side) {
            return Err(Error::UnexpectedDevice);
        }
        Ok(Self {
            command: match side {
                Side::Left => 0x17,
                Side::Right => 0x18,
            },
            payload: packet.write_rf(buffer)?,
        })
    }

    pub fn read_pipe(side: Side) -> Frame<'static> {
        Frame {
            command: match side {
                Side::Left => 0x1f,
                Side::Right => 0x211,
            },
            payload: &[],
        }
    }

    pub fn received(&self, side: Side) -> Result<&'a [u8], Error> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(Error::InvalidLength);
        }
        match self.command {
            command if command == Self::read_pipe(side).command | 0x8000 => Ok(self.payload),
            0x801f | 0x8211 => Err(Error::UnexpectedDevice),
            _ => Err(Error::UnexpectedCommand),
        }
    }
}

impl Half {
    pub(super) fn clear_battery(&mut self) {
        let old = self.readings();
        self.monitor = Default::default();
        self.sync_battery(old);
    }

    pub fn battery_wake_in_ms(&self, now_ms: u32) -> u32 {
        self.monitor.wake_in_ms(now_ms)
    }

    pub(super) fn age_battery(&mut self, now_ms: u32) {
        if self.monitor.refresh_in_ms(now_ms) == 0
            && (self.monitor.status().is_some() || self.monitor.level().is_some())
        {
            let old = self.readings();
            self.monitor.refresh(now_ms);
            self.sync_battery(old);
        }
    }

    fn readings(&self) -> (Option<[u8; 3]>, Option<u8>) {
        (self.monitor.report(), self.monitor.status())
    }

    fn sync_battery(&mut self, old: (Option<[u8; 3]>, Option<u8>)) {
        let (level, status) = self.readings();
        if old.1.is_some() && status.is_none() {
            self.pending_status = Some(BATTERY_UNAVAILABLE);
        }
        if old.0 != level {
            self.pending_level = Some(level.unwrap_or([BATTERY_UNAVAILABLE, 0, 0]));
        }
        self.set_battery(self.monitor.battery());
    }

    pub fn battery_request(&mut self, now_ms: u32) -> Option<Frame<'static>> {
        let old = self.readings();
        let request = self.monitor.request(now_ms);
        self.sync_battery(old);
        request.map(|command| Frame {
            command,
            payload: &[],
        })
    }

    pub fn battery_event(&mut self, frame: Frame<'_>) -> Result<(), Error> {
        let old = self.readings();
        self.monitor.accept(frame.command, frame.payload)?;
        self.sync_battery(old);
        if frame.command & 0x3fff == 0x22 {
            self.pending_status = self.monitor.status();
        }
        Ok(())
    }
}

pub struct Decoder {
    bytes: [u8; MAX_FRAME],
    len: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Self {
            bytes: [0; MAX_FRAME],
            len: 0,
        }
    }
}

// Linking memmove would exceed the scanner flash budget.
pub(crate) fn consume(bytes: &mut [u8], len: &mut usize, consumed: usize) {
    *len -= consumed;
    for i in 0..*len {
        bytes[i] = bytes[consumed + i];
    }
}

#[test]
fn consuming_a_frame_preserves_each_possible_suffix() {
    for size in 0..=MAX_FRAME {
        for count in 0..=size {
            let mut frame: [u8; MAX_FRAME] = core::array::from_fn(|i| i as u8);
            let original = frame;
            let mut len = size;
            consume(&mut frame, &mut len, count);
            assert_eq!(&frame[..len], &original[count..size]);
        }
    }
}

impl Decoder {
    /// Accept a burst from the data ready signal. Dispatch only complete frames.
    pub fn receive(
        &mut self,
        bytes: &[u8],
        mut deliver: impl FnMut(Frame<'_>),
    ) -> Result<(), Error> {
        let mut error = None;
        for &byte in bytes {
            self.bytes[self.len] = byte;
            self.len += 1;
            while self.len >= 6 {
                let consumed = match Frame::parse(&self.bytes[..self.len]) {
                    Ok((frame, rest)) => {
                        deliver(frame);
                        self.len - rest.len()
                    }
                    Err(Error::Truncated) => break,
                    Err(e) => self.resync(e, &mut error),
                };
                consume(&mut self.bytes, &mut self.len, consumed);
            }
        }
        error.map_or(Ok(()), Err)
    }

    fn resync(&self, e: Error, error: &mut Option<Error>) -> usize {
        let skip = self.bytes[1..self.len]
            .iter()
            .position(|&b| b == b'D')
            .map_or(self.len, |n| n + 1);
        // On a CRC failure require the entire fixed header before resynchronising.
        let expected: &[u8] = if self.bytes[2] == 2 {
            WRITE_ACK
        } else {
            MARKER
        };
        if (e != Error::InvalidCrc || skip >= 6)
            && (skip >= 4 || self.bytes[skip + 1] == b'S')
            && expected.starts_with(&self.bytes[..skip])
        {
            skip
        } else {
            error.get_or_insert(e);
            if e == Error::InvalidCrc {
                self.len
            } else {
                skip
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupState {
    WaitMs(u32),
    Blocked,
    Ready,
    TimedOut,
    Rejected(u16),
    Restarted,
}

enum Phase {
    Quiet(u32),
    Send,
    Pending,
    Stopped(StartupState),
}

enum PairingChange {
    None,
    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    Reset,
    Disable,
    Verify,
    Selecting {
        delay_ms: u32,
    },
}

pub struct Startup {
    stage: usize,
    phase: Phase,
    since: u32,
    timeout_ms: u32,
    pub(super) radio: Option<(Side, rf::Address)>,
    change: PairingChange,
    reply_4: [u8; 6],
    reply_5: [u8; 8],
}

impl Startup {
    const IDENTITY_STAGE: usize = 1;
    const COMMANDS: [u16; 3] = [APP_STATUS, DEVICE_ADDRESS, 5];
    const ADDRESS_STEP: usize = 2;

    pub fn new(now_ms: u32, quiet_ms: u32, timeout_ms: u32) -> Self {
        Self {
            stage: 0,
            phase: Phase::Quiet(quiet_ms),
            since: now_ms,
            timeout_ms,
            radio: None,
            change: PairingChange::None,
            reply_4: [0; 6],
            reply_5: [0; 8],
        }
    }

    #[cfg(any(
        test,
        all(feature = "shared-spi", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn retry_monitor(&mut self, now: u32) -> u32 {
        const BACKOFF_MS: u32 = 250;
        *self = Self::new(now, BACKOFF_MS, self.timeout_ms);
        BACKOFF_MS
    }

    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn stale(&self, command: u16) -> bool {
        match self.stage {
            0 => {
                matches!(self.phase, Phase::Quiet(_) | Phase::Send)
                    && matches!(command, 0x8001 | 0x8002 | 0x8004 | 0x8005)
            }
            1 => command == 0x8001,
            _ => false,
        }
    }

    #[cfg(any(
        test,
        all(feature = "dock-budget", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn start_now(&mut self) {
        self.phase = Phase::Quiet(0);
    }

    pub(super) fn for_radio(
        now_ms: u32,
        quiet_ms: u32,
        timeout_ms: u32,
        side: Side,
        address: rf::Address,
    ) -> Self {
        Self {
            radio: Some((side, address)),
            ..Self::new(now_ms, quiet_ms, timeout_ms)
        }
    }

    /// Restart the radio as stock does on docking. Disable only works while a role is running.
    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(super) fn reset_radio(&mut self) {
        // The stock loader listens for about 300 ms first.
        self.timeout_ms = 1500;
        self.change = PairingChange::Reset;
    }

    #[cfg(all(feature = "dock-budget", any(test, target_os = "none")))]
    pub(super) fn resetting(&self) -> bool {
        matches!(self.change, PairingChange::Reset)
    }

    #[cfg(not(all(feature = "dock-budget", any(test, target_os = "none"))))]
    fn resetting(&self) -> bool {
        false
    }

    pub(super) fn replace_pairing(&mut self) {
        self.change = PairingChange::Disable;
    }

    pub(super) fn select_address(&mut self, address: rf::Address) {
        let address_stage = Self::COMMANDS.len() + Self::ADDRESS_STEP;
        if (self.stage < address_stage
            || self.stage == address_stage && matches!(self.phase, Phase::Send))
            && !matches!(self.phase, Phase::Stopped(_))
            && let Some((_, target)) = &mut self.radio
        {
            *target = address;
        }
    }

    pub(super) fn stopping(&self) -> bool {
        !matches!(self.change, PairingChange::None) && !matches!(self.phase, Phase::Stopped(_))
    }

    pub(super) fn draining(&self) -> bool {
        self.stopping() && self.stage < Self::COMMANDS.len()
    }

    fn request(&self) -> Option<Frame<'_>> {
        if self.resetting() {
            return Some(Frame {
                command: 3,
                payload: &[],
            });
        }
        if let Some(&command) = Self::COMMANDS.get(self.stage) {
            return Some(Frame {
                command,
                payload: &[],
            });
        }
        let (side, address) = self.radio.as_ref()?;
        let (command, payload): (_, &[u8]) = match self.stage - Self::COMMANDS.len() {
            0 if matches!(self.change, PairingChange::Disable) => (0x12, &[]),
            0 => (0x13, &[2]),
            1 => (0x217, &[8]),
            Self::ADDRESS_STEP => (0x219, address.bytes()),
            3 => (0x11, &[]),
            4 => (0x15, if *side == Side::Left { &[1] } else { &[2] }),
            _ => return None,
        };
        Some(Frame { command, payload })
    }

    fn shared_deadline(&self) -> bool {
        matches!(
            self.change,
            PairingChange::Verify | PairingChange::Selecting { .. }
        )
    }

    pub(super) fn wake_in_ms(&self, now_ms: u32) -> Option<u32> {
        let delay = match self.phase {
            Phase::Quiet(delay) => delay,
            Phase::Pending => self.timeout_ms,
            Phase::Send if self.shared_deadline() => self.timeout_ms,
            _ => return None,
        };
        Some(delay.saturating_sub(now_ms.wrapping_sub(self.since)))
    }

    pub(super) fn quiet(&self, now_ms: u32) -> bool {
        self.stage == 0
            && matches!(self.phase, Phase::Quiet(delay) if now_ms.wrapping_sub(self.since) < delay)
    }

    pub(super) fn outcome(&self) -> Option<StartupState> {
        match self.phase {
            Phase::Stopped(state) => Some(state),
            Phase::Send if self.request().is_none() => Some(StartupState::Ready),
            _ => None,
        }
    }

    pub(super) fn expire(&mut self, now_ms: u32) {
        if matches!(self.phase, Phase::Pending)
            && matches!(self.change, PairingChange::Disable)
            && self.stage == Self::COMMANDS.len()
            && now_ms.wrapping_sub(self.since) >= self.timeout_ms
        {
            self.since = self.since.wrapping_add(self.timeout_ms);
            self.stage = Self::IDENTITY_STAGE;
            self.phase = Phase::Send;
            self.change = PairingChange::Verify;
        }
        if !matches!(self.phase, Phase::Stopped(_))
            && (matches!(self.phase, Phase::Pending) || self.shared_deadline())
            && now_ms.wrapping_sub(self.since) >= self.timeout_ms
        {
            // The restart notice can be lost. Setup copes with a radio that ignored the reset.
            self.phase = Phase::Stopped(if self.resetting() {
                StartupState::Restarted
            } else {
                StartupState::TimedOut
            });
        }
    }

    /// Resume on a deadline, a reply or transport capacity. Never send loader commands.
    pub fn advance(&mut self, now_ms: u32, send: impl FnOnce(Frame<'_>) -> bool) -> StartupState {
        self.expire(now_ms);
        let elapsed = now_ms.wrapping_sub(self.since);
        match self.phase {
            Phase::Quiet(delay) if elapsed < delay => return StartupState::WaitMs(delay - elapsed),
            Phase::Pending => return StartupState::WaitMs(self.timeout_ms - elapsed),
            Phase::Stopped(state) => return state,
            _ => (),
        }
        let Some(frame) = self.request() else {
            return StartupState::Ready;
        };
        if self.timeout_ms == 0 {
            self.phase = Phase::Stopped(StartupState::TimedOut);
            return StartupState::TimedOut;
        }
        if !send(frame) {
            self.phase = Phase::Send;
            return StartupState::Blocked;
        }
        if !self.shared_deadline() {
            self.since = now_ms;
        }
        self.phase = Phase::Pending;
        StartupState::WaitMs(self.timeout_ms - now_ms.wrapping_sub(self.since))
    }

    pub fn accept(&mut self, now_ms: u32, reply: Frame<'_>) -> Result<(), Error> {
        self.expire(now_ms);
        if reply.command == RESTARTED
            && !matches!(self.phase, Phase::Stopped(StartupState::Restarted))
        {
            if !reply.payload.is_empty() {
                return Err(Error::InvalidLength);
            }
            self.phase = Phase::Stopped(StartupState::Restarted);
            return Ok(());
        }
        if self.resetting() {
            return Ok(());
        }
        let expected = Self::COMMANDS
            .get(self.stage)
            .map_or(0x8002, |cmd| cmd | 0x8000);
        if !matches!(self.phase, Phase::Pending) || reply.command != expected {
            if self.draining()
                && matches!(
                    (reply.command, reply.payload),
                    (0x8001, [1]) | (0x8004, [_, _, _, _, _, _])
                )
            {
                return Ok(());
            }
            return Err(Error::UnexpectedCommand);
        }
        match (reply.command, reply.payload) {
            (0x8001, [1]) => (),
            (0x8002, [0, 0]) => {
                if matches!(self.change, PairingChange::Disable) {
                    self.change = PairingChange::Selecting { delay_ms: 1 };
                    self.since = now_ms;
                    self.phase = Phase::Send;
                    return Ok(());
                }
                self.change = PairingChange::None;
            }
            (0x8002, [2, 0]) => return Ok(()),
            (0x8002, [lo, hi]) => {
                let code = u16::from_le_bytes([*lo, *hi]);
                if code == 0x0104
                    && self.stage == Self::COMMANDS.len()
                    && matches!(self.change, PairingChange::None)
                {
                    self.change = PairingChange::Disable;
                    self.phase = Phase::Send;
                    return Ok(());
                }
                if code == 0x0104
                    && let PairingChange::Selecting { delay_ms } = &mut self.change
                {
                    let elapsed = now_ms.wrapping_sub(self.since);
                    self.phase =
                        Phase::Quiet(elapsed.saturating_add(*delay_ms).min(self.timeout_ms));
                    *delay_ms = delay_ms.saturating_mul(2);
                    return Ok(());
                }
                self.phase = Phase::Stopped(StartupState::Rejected(code));
                return Ok(());
            }
            (0x8004, data) if data.len() == 6 => {
                if matches!(self.change, PairingChange::Verify) {
                    if data != self.reply_4 {
                        return Err(Error::UnexpectedDevice);
                    }
                    self.change = PairingChange::Selecting { delay_ms: 1 };
                    self.stage = Self::COMMANDS.len();
                    self.phase = Phase::Send;
                    return Ok(());
                }
                self.reply_4.copy_from_slice(data);
            }
            (0x8005, data) if data.len() == 8 => self.reply_5.copy_from_slice(data),
            _ => return Err(Error::InvalidLength),
        }
        self.phase = Phase::Send;
        self.stage += 1;
        Ok(())
    }

    #[cfg(any(test, all(target_os = "none", feature = "mixed-budget")))]
    pub(super) fn identity(&self) -> [u8; 6] {
        self.reply_4
    }

    pub fn complete(&self) -> Option<([u8; 6], [u8; 8])> {
        (self.outcome() == Some(StartupState::Ready)).then_some((self.reply_4, self.reply_5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selecting(start: u32) -> Startup {
        let mut setup = Startup::for_radio(start, 0, 10, Side::Left, rf::Address::new(1).unwrap());
        setup.replace_pairing();
        for (command, response, payload) in [
            (1, 0x8001, &[1][..]),
            (4, 0x8004, &[0; 6]),
            (5, 0x8005, &[0; 8]),
            (0x12, 0x8002, &[0, 0]),
        ] {
            assert_eq!(
                setup.advance(start, |frame| frame.command == command),
                StartupState::WaitMs(10)
            );
            setup
                .accept(
                    start,
                    Frame {
                        command: response,
                        payload,
                    },
                )
                .unwrap();
        }
        setup
    }

    #[test]
    fn busy_role_retries_share_a_deadline_across_clock_wrap() {
        let start = u32::MAX - 3;
        let mut setup = selecting(start);
        for (elapsed, wait) in [(0, 1), (1, 2), (3, 4), (7, 3)] {
            let now = start.wrapping_add(elapsed);
            assert_eq!(
                setup.advance(now, |frame| frame.command == 0x13),
                StartupState::WaitMs(10 - elapsed)
            );
            setup
                .accept(
                    now,
                    Frame {
                        command: 0x8002,
                        payload: &[4, 1],
                    },
                )
                .unwrap();
            assert_eq!(setup.advance(now, |_| panic!()), StartupState::WaitMs(wait));
        }
        let deadline = start.wrapping_add(10);
        assert_eq!(
            setup.advance(deadline, |_| panic!()),
            StartupState::TimedOut
        );
        assert_eq!(
            setup.accept(
                deadline,
                Frame {
                    command: 0x8002,
                    payload: &[0, 0]
                }
            ),
            Err(Error::UnexpectedCommand)
        );
        assert!(setup.complete().is_none());
    }

    #[test]
    fn changing_pairing_stops_on_a_late_reply_restart_or_unexpected_status() {
        use StartupState::*;
        for (command, payload, now, expected) in [
            (0x8002, &[0, 0][..], 10, TimedOut),
            (0x8002, &[0x0b, 1], 3, Rejected(0x10b)),
            (RESTARTED, &[], 1, Restarted),
        ] {
            let mut setup = selecting(0);
            assert_eq!(setup.advance(0, |_| false), Blocked);
            assert_eq!(setup.advance(1, |frame| frame.command == 0x13), WaitMs(9));
            let result = setup.accept(now, Frame { command, payload });
            assert_eq!(
                result,
                if expected == TimedOut {
                    Err(Error::UnexpectedCommand)
                } else {
                    Ok(())
                }
            );
            assert_eq!(setup.advance(11, |_| panic!()), expected);
            assert!(setup.complete().is_none());
        }
    }

    #[test]
    fn stock_queries_match_and_bad_data_cannot_be_delivered() {
        for (command, crc) in [
            (1, [0x4c, 0x68]),
            (4, [0x09, 0xd4]),
            (5, [0xbd, 0xa2]),
            (0x25, [0xf3, 0x95]),
            (0x22, [0xde, 0xc4]),
            (0x21, [0x02, 0x5f]),
        ] {
            let frame = Frame {
                command,
                payload: &[],
            };
            let mut data = [0; 8];
            frame.encode(&mut data).unwrap();
            assert_eq!(data, [68, 83, command as u8, 0, 8, 0, crc[0], crc[1]]);
            assert_eq!(Frame::parse(&data), Ok((frame, &[][..])));
            for len in 0..8 {
                assert!(Frame::parse(&data[..len]).is_err());
            }
            for i in 0..8 {
                let mut corrupt = data;
                corrupt[i] ^= 1;
                assert!(Frame::parse(&corrupt).is_err());
            }
        }
        assert_eq!(Frame::parse(b"DSxx\x07\0"), Err(Error::InvalidLength));
        assert_eq!(Frame::parse(b"DSxx\x49\0"), Err(Error::InvalidLength));
    }

    #[test]
    fn physical_sides_have_separate_radio_pipes() {
        for (side, tx, rx) in [(Side::Left, 0x17, 0x801f), (Side::Right, 0x18, 0x8211)] {
            let query = match side {
                Side::Left => [68, 83, 0x1f, 0, 8, 0, 0xb1, 0xd1],
                Side::Right => [68, 83, 0x11, 2, 8, 0, 0x8b, 0x1d],
            };
            assert_eq!(Frame::read_pipe(side).encode(&mut [0; 8]).unwrap(), query);
            let mut buffer = [0; MAX_RF_SIZE];
            let keys = Packet {
                command: 10,
                device: rf::side_device(side),
                payload: &[1, 0, 0, 0, 0],
                more: false,
            };
            let frame = Frame::radio(side, keys, &mut buffer).unwrap();
            assert_eq!(frame.command, tx);
            let mut bytes = [0; MAX_FRAME];
            let encoded = frame.encode(&mut bytes).unwrap();
            let (parsed, tail) = Frame::parse(encoded).unwrap();
            let (inner, outer) = match side {
                Side::Left => (0xce, [0x79, 0xaa]),
                Side::Right => (0xb7, [0xcd, 0x3f]),
            };
            assert_eq!(
                encoded,
                &[
                    68,
                    83,
                    tx as u8,
                    0,
                    19,
                    0,
                    68,
                    80,
                    10,
                    keys.device,
                    5,
                    inner,
                    1,
                    0,
                    0,
                    0,
                    0,
                    outer[0],
                    outer[1]
                ]
            );
            assert!(tail.is_empty());
            assert_eq!(Packet::from_rf(parsed.payload), Ok((keys, &[][..])));
            let other = if side == Side::Left {
                Side::Right
            } else {
                Side::Left
            };
            let frame = Frame {
                command: rx,
                payload: &[1; 64],
            };
            assert_eq!(frame.received(other), Err(Error::UnexpectedDevice));
            assert_eq!(frame.received(side), Ok(&[1; 64][..]));
            assert_eq!(frame.encode(&mut bytes).unwrap().len(), MAX_FRAME);
        }
    }
}
