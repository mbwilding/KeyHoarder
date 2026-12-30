#![no_std]
#![forbid(unsafe_code)]

pub mod rf;
pub mod spi;

const HEADER: usize = 4;
const MORE: u8 = 0x80;
const DELIMITER: [u8; 2] = 0x5044_u16.to_le_bytes();
pub const SLOT_SIZE: usize = 32;
pub const MAX_PAYLOAD: usize = SLOT_SIZE - HEADER;
pub const MAX_RF_SIZE: usize = DELIMITER.len() + SLOT_SIZE;
pub const WIRED_SCANNER: &[u8; 16] = b"KH:Defy:Wired:v1";
pub const FAST_WIRED: &[u8] = b"DFY1ms";
pub const FAST_DISCONNECT_MS: u32 = 50;
pub const HAS_KEYS: u8 = 10;
pub const BATTERY_UNAVAILABLE: u8 = 0xfe;
pub const BATTERY_SAVING: u8 = 42;
pub mod bluetooth_lights {
    pub const COMMAND: u8 = 26;
    pub const RED: u8 = 1;
    pub const GREEN: u8 = 2;
    pub const BLUE: u8 = 3;
    pub const WHITE: u8 = 4;
    pub const OFF: u8 = 5;
    pub const RANGE: u8 = 0xb1;

    pub fn range(data: &[u8; 18]) -> Option<[u8; 4]> {
        let mut run = [0, 0, 0, data[17] >> 4];
        for i in 0..35 {
            let value = (data[i / 2] >> (4 * (i % 2))) & 15;
            if value == 0 {
                continue;
            }
            if run[1] == 0 {
                run[0] = i as u8;
                run[2] = value;
            } else if run[0] + run[1] != i as u8 || run[2] != value {
                return None;
            }
            run[1] += 1;
        }
        Some(run)
    }

    pub fn expand([start, len, value, ambient]: [u8; 4]) -> Option<[u8; 18]> {
        let end = start.checked_add(len)?;
        if end > 35 || value > 15 || ambient > 15 {
            return None;
        }
        let mut data = [0; 18];
        for i in usize::from(start)..usize::from(end) {
            data[i / 2] |= value << (4 * (i % 2));
        }
        data[17] |= ambient << 4;
        Some(data)
    }

    pub const BREATHE: u8 = 8;

    #[test]
    fn compact_ranges_preserve_thumb_and_ambient_status() {
        for run in [
            [0, 0, 0, RED | BREATHE],
            [1, 5, WHITE, 0],
            [34, 1, GREEN, BLUE | BREATHE],
        ] {
            assert_eq!(range(&expand(run).unwrap()), Some(run));
        }
        let mut data = expand([2, 1, BLUE, 0]).unwrap();
        data[2] = WHITE;
        assert_eq!(range(&data), None);
        assert_eq!(expand([34, 2, BLUE, 0]), None);
    }
}
pub const ROWS: usize = 5;

const CRC8: [u8; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < table.len() {
        let mut crc = i as u8;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc << 1) ^ if crc & 0x80 == 0 { 0 } else { 0x07 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

pub use keyboard_links::Side;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    Half(Side),
    Update,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    InvalidLength,
    InvalidDelimiter,
    InvalidCrc,
    UnexpectedCommand,
    UnexpectedDevice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    pub command: u8,
    pub device: u8,
    pub more: bool,
    pub payload: &'a [u8],
}

/// An owned decoded packet for queues that never expose wire bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedPacket {
    command: u8,
    device: u8,
    flags: u8,
    payload: [u8; MAX_PAYLOAD],
}

impl TryFrom<Packet<'_>> for OwnedPacket {
    type Error = Error;

    fn try_from(packet: Packet<'_>) -> Result<Self, Self::Error> {
        let flags = packet.flags()?;
        let mut payload = [0; MAX_PAYLOAD];
        payload[..packet.payload.len()].copy_from_slice(packet.payload);
        Ok(Self {
            command: packet.command,
            device: packet.device,
            flags,
            payload,
        })
    }
}

impl OwnedPacket {
    pub fn packet(&self) -> Packet<'_> {
        Packet {
            command: self.command,
            device: self.device,
            more: self.flags & MORE != 0,
            payload: &self.payload[..usize::from(self.flags & !MORE)],
        }
    }
}

impl<'a> Packet<'a> {
    fn decode(bytes: &'a [u8]) -> Result<(Self, &'a [u8]), Error> {
        let &[command, device, flags, crc, ref body @ ..] = bytes else {
            return Err(Error::Truncated);
        };
        let len = usize::from(flags & !MORE);
        if len > MAX_PAYLOAD {
            return Err(Error::InvalidLength);
        }
        let (payload, rest) = body.split_at_checked(len).ok_or(Error::Truncated)?;
        let packet = Self {
            command,
            device,
            more: flags & MORE != 0,
            payload,
        };
        if packet.crc(flags) != crc {
            return Err(Error::InvalidCrc);
        }
        Ok((packet, rest))
    }

    pub fn from_spi_slot(slot: &'a [u8; SLOT_SIZE]) -> Result<Self, Error> {
        Self::decode(slot).map(|(packet, _)| packet)
    }

    pub fn from_rf(bytes: &'a [u8]) -> Result<(Self, &'a [u8]), Error> {
        let (prefix, body) = bytes
            .split_at_checked(DELIMITER.len())
            .ok_or(Error::Truncated)?;
        if prefix != DELIMITER {
            return Err(Error::InvalidDelimiter);
        }
        Self::decode(body)
    }

    fn flags(&self) -> Result<u8, Error> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(Error::InvalidLength);
        }
        Ok(self.payload.len() as u8 | if self.more { MORE } else { 0 })
    }

    fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        let flags = self.flags()?;
        out[..HEADER].copy_from_slice(&[self.command, self.device, flags, self.crc(flags)]);
        let len = HEADER + self.payload.len();
        out[HEADER..len].copy_from_slice(self.payload);
        Ok(len)
    }

    pub fn to_spi_slot(&self) -> Result<[u8; SLOT_SIZE], Error> {
        let mut slot = [0; SLOT_SIZE];
        self.encode(&mut slot)?;
        Ok(slot)
    }

    pub fn write_rf<'b>(&self, out: &'b mut [u8; MAX_RF_SIZE]) -> Result<&'b [u8], Error> {
        let (prefix, body) = out.split_at_mut(DELIMITER.len());
        prefix.copy_from_slice(&DELIMITER);
        let len = self.encode(body)?;
        Ok(&out[..DELIMITER.len() + len])
    }

    fn crc(&self, flags: u8) -> u8 {
        let mut crc = 0_u8;
        for byte in [self.command, self.device, flags, 0]
            .iter()
            .chain(self.payload)
        {
            crc = CRC8[usize::from(crc ^ byte)];
        }
        crc
    }

    pub fn key_state(&self) -> Result<(Side, [u8; ROWS]), Error> {
        if self.command != HAS_KEYS {
            return Err(Error::UnexpectedCommand);
        }
        let side = match self.device {
            1 | 3 | 9 => Side::Left,
            2 | 4 | 10 => Side::Right,
            _ => return Err(Error::UnexpectedDevice),
        };
        let rows = self.payload.try_into().map_err(|_| Error::InvalidLength)?;
        Ok((side, rows))
    }
}
