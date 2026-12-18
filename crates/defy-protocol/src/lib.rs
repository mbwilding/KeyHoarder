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
pub const HAS_KEYS: u8 = 10;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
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

    fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(Error::InvalidLength);
        }
        let flags = self.payload.len() as u8 | if self.more { MORE } else { 0 };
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
