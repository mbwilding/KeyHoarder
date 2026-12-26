//! One receive turn on a stable view of the RF gateway ring.
use super::{DELIMITER, Error, HEADER, MAX_RF_SIZE, MORE, Packet, ROWS};

pub trait Radio {
    type Error;
    fn read(&mut self, side: super::Side, buffer: &mut [u8]) -> Result<usize, Self::Error>;
    fn free(&mut self, side: super::Side) -> Result<usize, Self::Error>;
    /// An error means the gateway accepted no bytes.
    fn send(&mut self, side: super::Side, frame: &[u8]) -> Result<(), Self::Error>;
}

pub const QUEUE_CAPACITY: usize = 127;
pub const RF_ADDRESS: u8 = 50;
pub const HALF_ADDRESS_OFFSET: u32 = 0x001f_f000;

/// The alternate bit changes on each new press of that switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyReport {
    pub rows: [u8; ROWS],
    alternate: [u8; ROWS],
}

impl KeyReport {
    pub fn new(rows: [u8; ROWS], alternate: [u8; ROWS]) -> Self {
        Self {
            rows,
            alternate: core::array::from_fn(|i| alternate[i] & rows[i]),
        }
    }

    pub fn repeated(self, previous: Self) -> [u8; ROWS] {
        core::array::from_fn(|i| {
            self.rows[i] & previous.rows[i] & (self.alternate[i] ^ previous.alternate[i])
        })
    }

    pub fn subset(self, mask: [u8; ROWS]) -> Self {
        Self::new(
            core::array::from_fn(|i| self.rows[i] & mask[i]),
            self.alternate,
        )
    }

    pub fn encode(self, out: &mut [u8; ROWS * 2]) -> &[u8] {
        if self.rows == [0; ROWS] {
            return &[];
        }
        out[..ROWS].copy_from_slice(&self.rows);
        let mut len = ROWS;
        if self.alternate != [0; ROWS] {
            for (row, bits) in self.rows.into_iter().zip(self.alternate) {
                if row != 0 {
                    out[len] = bits;
                    len += 1;
                }
            }
        }
        &out[..len]
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let (rows, mut extra) = bytes
            .split_first_chunk::<ROWS>()
            .ok_or(Error::InvalidLength)?;
        let mut alternate = [0; ROWS];
        if !extra.is_empty() {
            for (&row, bits) in rows.iter().zip(&mut alternate) {
                if row != 0 {
                    let (&value, rest) = extra.split_first().ok_or(Error::InvalidLength)?;
                    if value & !row != 0 {
                        return Err(Error::InvalidLength);
                    }
                    *bits = value;
                    extra = rest;
                }
            }
            if !extra.is_empty() || alternate == [0; ROWS] {
                return Err(Error::InvalidLength);
            }
        }
        Ok(Self {
            rows: *rows,
            alternate,
        })
    }
}

/// Optional CONNECTED payload. Only a queued report can be acknowledged here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Handover {
    pub held: KeyReport,
    pub queued: bool,
}

impl Handover {
    pub const OFFER: &'static [u8] = b"DFK4";
    pub const ACCEPT: &'static [u8] = &[0x40];
    pub const SEEN: &'static [u8] = &[0x41];

    pub fn encode(self, out: &mut [u8; 4 + ROWS * 2]) -> &[u8] {
        if self.held.rows == [0; ROWS] {
            return Self::OFFER;
        }
        out[..4].copy_from_slice(if self.queued { b"DFK6" } else { b"DFK5" });
        out[4..4 + ROWS].copy_from_slice(&self.held.rows);
        out[4 + ROWS..].copy_from_slice(&self.held.alternate);
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes == Self::OFFER {
            return Some(Self::default());
        }
        let (tag, rows) = bytes.split_first_chunk::<4>()?;
        let queued = match tag {
            b"DFK5" => false,
            b"DFK6" => true,
            _ => return None,
        };
        let (&rows, bits) = rows.split_first_chunk::<ROWS>()?;
        let held = KeyReport::new(rows, bits.try_into().ok()?);
        (rows != [0; ROWS] && held.alternate == bits).then_some(Self { held, queued })
    }

    pub fn reply(self, previous: Option<KeyReport>, session: Session) -> [u8; 1] {
        let seen = self.queued && previous == Some(self.held);
        [0x40 | (session.0 << 1) | u8::from(seen)]
    }
}

/// A one-byte charge status that also reports an idle matrix on a negotiated link.
pub const IDLE_STATUS: u8 = 0xa9;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Session(u8);

impl Session {
    pub fn next(self) -> Self {
        Self((self.0 + 1) & 31)
    }

    pub fn confirmation(payload: &[u8]) -> Option<(Self, bool)> {
        match payload {
            &[byte @ 0x40..=0x7f] => Some((Self((byte >> 1) & 31), byte & 1 != 0)),
            _ => None,
        }
    }

    pub fn idle_status(self, status: u8) -> Option<[u8; 1]> {
        let code = match status {
            0..=3 => status,
            255 => 4,
            _ => return None,
        };
        Some([(self.0 << 3) | code])
    }

    pub fn read_idle(self, payload: &[u8]) -> Option<u8> {
        let &[byte] = payload else { return None };
        if byte >> 3 != self.0 {
            return None;
        }
        match byte & 7 {
            status @ 0..=3 => Some(status),
            4 => Some(255),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address([u8; 4]);

impl Address {
    pub fn new(value: u32) -> Option<Self> {
        (value != 0 && value != u32::MAX).then_some(Self(value.to_le_bytes()))
    }

    pub fn bytes(&self) -> &[u8; 4] {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receive {
    Incomplete,
    Blocked,
    Discard(Error),
    Accepted(usize),
}

impl Receive {
    pub fn consumed(self) -> usize {
        match self {
            Self::Incomplete | Self::Blocked => 0,
            Self::Discard(_) => 1,
            Self::Accepted(len) => len,
        }
    }
}

/// The gateway reports a maximum load one byte smaller than its ring.
/// Return false from accept to retain the current frame for the next turn.
pub fn receive(
    first: &[u8],
    second: &[u8],
    max_load: usize,
    accept: impl FnOnce(Packet<'_>) -> bool,
) -> Receive {
    let mut joined = [0; MAX_RF_SIZE];
    let data = if second.is_empty() || first.len() >= MAX_RF_SIZE {
        first
    } else {
        let take = second.len().min(MAX_RF_SIZE - first.len());
        joined[..first.len()].copy_from_slice(first);
        joined[first.len()..first.len() + take].copy_from_slice(&second[..take]);
        &joined[..first.len() + take]
    };
    const PREFIX: usize = DELIMITER.len() + HEADER;
    if let [_, _, _, _, flags, _, ..] = data
        && data.starts_with(&DELIMITER)
        && PREFIX + usize::from(flags & !MORE) >= max_load
    {
        return Receive::Discard(Error::InvalidLength);
    }
    match Packet::from_rf(data) {
        Ok((packet, rest)) => {
            if accept(packet) {
                Receive::Accepted(data.len() - rest.len())
            } else {
                Receive::Blocked
            }
        }
        Err(Error::Truncated) => Receive::Incomplete,
        Err(error) => Receive::Discard(error),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transmit<T> {
    Idle,
    Blocked,
    Submitted(T),
}

/// Stock queue semantics. A send attempt removes the frame even on an error return.
pub type Transmitter = PacketQueue<QUEUE_CAPACITY>;

pub struct PacketQueue<const N: usize> {
    packets: [[u8; super::SLOT_SIZE]; N],
    head: u8,
    count: u8,
    connected: bool,
}

impl<const N: usize> Default for PacketQueue<N> {
    fn default() -> Self {
        const { assert!(N > 0 && N <= u8::MAX as usize) };
        Self {
            packets: [[0; super::SLOT_SIZE]; N],
            head: 0,
            count: 0,
            connected: false,
        }
    }
}

impl<const N: usize> PacketQueue<N> {
    pub fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
        if !connected {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
    }

    pub fn queued(&self) -> usize {
        self.count.into()
    }

    pub fn enqueue(&mut self, packet: Packet<'_>) -> Result<bool, Error> {
        if !self.connected || self.queued() >= N {
            return Ok(false);
        }
        let tail = (usize::from(self.head) + self.queued()) % N;
        self.packets[tail] = packet.to_spi_slot()?;
        self.count += 1;
        Ok(true)
    }

    fn pop_front(&mut self) {
        self.count -= 1;
        self.head = (self.head + 1) % N as u8;
    }

    pub fn cancel_front_if(&mut self, matches: impl FnOnce(Packet<'_>) -> bool) -> bool {
        if self.count == 0 {
            return false;
        }
        let slot = &self.packets[usize::from(self.head)];
        if !Packet::from_spi_slot(slot).is_ok_and(matches) {
            return false;
        }
        self.pop_front();
        true
    }

    pub fn transmit<T>(&mut self, free: usize, send: impl FnOnce(&[u8]) -> T) -> Transmit<T> {
        let Ok(result) = self.try_transmit(free, |bytes| {
            Ok::<_, core::convert::Infallible>(send(bytes))
        });
        result
    }

    /// Use Err only for a confirmed rejection before any bytes were accepted.
    pub fn try_transmit<T, E>(
        &mut self,
        free: usize,
        send: impl FnOnce(&[u8]) -> Result<T, E>,
    ) -> Result<Transmit<T>, E> {
        if self.count == 0 {
            return Ok(Transmit::Idle);
        }
        let slot = &self.packets[usize::from(self.head)];
        let size = HEADER + usize::from(slot[2] & !MORE);
        let len = DELIMITER.len() + size;
        if free < len {
            return Ok(Transmit::Blocked);
        }
        let mut frame = [0; MAX_RF_SIZE];
        frame[..DELIMITER.len()].copy_from_slice(&DELIMITER);
        frame[DELIMITER.len()..len].copy_from_slice(&slot[..size]);
        let result = send(&frame[..len])?;
        self.pop_front();
        Ok(Transmit::Submitted(result))
    }
}

const BROADCAST: u8 = 0;
pub const NEURON: u8 = 6;
pub fn side_device(side: super::Side) -> u8 {
    match side {
        super::Side::Left => 3,
        super::Side::Right => 4,
    }
}

pub fn outgoing(side: super::Side, packet: Packet<'_>) -> Result<Packet<'_>, Error> {
    if packet.device != BROADCAST && packet.device != side_device(side) {
        return Err(Error::UnexpectedDevice);
    }
    Ok(Packet {
        device: NEURON,
        ..packet
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Incoming<'a> {
    Deliver(Packet<'a>),
    Reconnect,
}

pub fn incoming(side: super::Side, packet: Packet<'_>) -> Incoming<'_> {
    if packet.device == side_device(side) {
        Incoming::Deliver(packet)
    } else {
        Incoming::Reconnect
    }
}
