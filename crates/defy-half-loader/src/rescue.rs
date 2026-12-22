//! Cabled Defy scanner. Only the four sectors covered by the keys trial may change.
use crate::{BASE, BLOCK, Bus, Error, PAGE, address, backup, inspect, program, region};
pub use dygma_protocol::Side;
use sha2::{Digest, Sha256};

#[cfg(all(feature = "host", not(target_os = "none")))]
pub mod client;

pub const WINDOW: usize = 4 * PAGE;
pub const KEYS_LEN: usize = 15_104;
pub fn product(side: Side) -> &'static str {
    match side {
        Side::Left => "Defy left recovery",
        Side::Right => "Defy right recovery",
    }
}

pub fn hello(side: Side) -> [u8; 8] {
    match side {
        Side::Left => *b"DFYL?001",
        Side::Right => *b"DFYR?001",
    }
}

pub fn ready(side: Side) -> [u8; 8] {
    let mut tag = hello(side);
    tag[4] = b'!';
    tag
}

pub fn tag(side: Side, mut value: [u8; 8]) -> [u8; 8] {
    value[7] = match side {
        Side::Left => b'L',
        Side::Right => b'R',
    };
    value
}

pub const BEFORE: [u8; 8] = *b"BEFORE-R";
pub const AFTER: [u8; 8] = *b"AFTER--R";
pub const DONE: [u8; 8] = *b"DONE---R";
pub const STOP: [u8; 8] = *b"STOP---R";

pub struct Boundary {
    addr: u8,
    pending: u8,
}

impl Boundary {
    pub fn new(side: Side) -> Self {
        Self {
            addr: address(side),
            pending: 0,
        }
    }

    pub fn check_read(&self, addr: u8, len: usize) -> Result<(), Error> {
        if addr != self.addr || !matches!(len, 1 | 4 | 28 | 44 | 256) {
            return Err(Error::Layout);
        }
        Ok(())
    }

    pub fn check(&mut self, addr: u8, bytes: &[u8]) -> Result<(), Error> {
        if addr != self.addr {
            return Err(Error::Layout);
        }
        let pending = core::mem::take(&mut self.pending);
        match (pending, bytes) {
            (0, [b'B' | b'I' | b'V' | b'F']) => Ok(()),
            (0, [op @ (b'R' | b'E' | b'W')]) => {
                self.pending = *op;
                Ok(())
            }
            (b'D', data) if data.len() == BLOCK => Ok(()),
            (op, data) if data.len() == 8 => {
                let start = crate::word(data, 0)
                    .checked_sub(BASE)
                    .ok_or(Error::Layout)? as usize;
                let len = crate::word(data, 4) as usize;
                match op {
                    b'R' if (len == BLOCK
                        && start.is_multiple_of(BLOCK)
                        && start < backup::SIZE)
                        || (len == crate::SEAL && start == 0) =>
                    {
                        Ok(())
                    }
                    b'E' if len == PAGE && start.is_multiple_of(PAGE) && start < WINDOW => Ok(()),
                    b'W' if len == BLOCK && start.is_multiple_of(BLOCK) && start < WINDOW => {
                        self.pending = b'D';
                        Ok(())
                    }
                    _ => Err(Error::Layout),
                }
            }
            _ => Err(Error::Layout),
        }
    }
}

const STOCK: [u8; 32] = [
    0x68, 0xb6, 0x6d, 0x53, 0x04, 0x4d, 0x72, 0xbb, 0x01, 0xea, 0x40, 0x39, 0x5a, 0x5b, 0x12, 0x4f,
    0x05, 0x18, 0xd4, 0xea, 0xa1, 0x1e, 0x68, 0x08, 0xb6, 0xb2, 0x13, 0x47, 0x76, 0x86, 0x9a, 0xfe,
];
const KEYS: [u8; 32] = [
    0xa3, 0x5c, 0x8e, 0x0b, 0x28, 0x9f, 0x0c, 0x9e, 0xd5, 0xf0, 0xbd, 0xd5, 0xb9, 0x17, 0x66, 0xb7,
    0x4f, 0xa1, 0xc5, 0xc4, 0x5d, 0xfe, 0xb3, 0x9b, 0xc5, 0xc5, 0x2d, 0xba, 0xb1, 0xdd, 0x17, 0x6a,
];
const REJOIN_KEYS: [u8; 32] = [
    0x04, 0x79, 0x30, 0xf6, 0x55, 0x38, 0xed, 0x1d, 0x26, 0x19, 0x74, 0x82, 0xc9, 0xef, 0xe3, 0x78,
    0x1c, 0x2a, 0x87, 0x37, 0x39, 0xd0, 0x8c, 0x65, 0x27, 0x75, 0xb2, 0xd4, 0x91, 0xfe, 0xb7, 0xf0,
];
const LEVELS_KEYS: [u8; 32] = [
    0xba, 0xbc, 0x1f, 0x17, 0x17, 0x5e, 0xc8, 0x21, 0x9f, 0xb1, 0x60, 0xbe, 0xdc, 0x4e, 0x2c, 0xf6,
    0x63, 0x3f, 0xb0, 0x87, 0xcf, 0xc8, 0x7e, 0x21, 0xb7, 0x3c, 0xea, 0x2f, 0x4e, 0x8a, 0x1d, 0x3b,
];
const SPI_KEYS: [u8; 32] = [
    0xd3, 0x60, 0x16, 0xb1, 0x6c, 0x4e, 0x6e, 0x03, 0xe9, 0x09, 0xde, 0x80, 0x48, 0x9f, 0x63, 0x3e,
    0x4b, 0x08, 0x48, 0xcc, 0xca, 0x94, 0x0f, 0x5e, 0x2a, 0x2f, 0xb5, 0xd4, 0x29, 0x1b, 0x3f, 0xca,
];
const FIRST_KEYS: [u8; 32] = [
    0xfa, 0x06, 0xb3, 0x4e, 0x8b, 0xe9, 0xe5, 0xdf, 0x1f, 0x20, 0x18, 0xa8, 0x98, 0x97, 0x8f, 0xba,
    0xe6, 0x80, 0x27, 0x75, 0x72, 0x50, 0x17, 0xea, 0x11, 0xae, 0xac, 0xfe, 0xb4, 0x57, 0xf2, 0x7c,
];
const PREVIOUS: [u8; 32] = [
    0x29, 0x01, 0x68, 0x5f, 0xc1, 0x97, 0x25, 0x0f, 0x1e, 0xbd, 0xa7, 0xe1, 0x2b, 0xaa, 0x7b, 0xcc,
    0x53, 0x34, 0x6d, 0x2f, 0x60, 0xd7, 0xd4, 0x78, 0x09, 0xb1, 0x4b, 0x29, 0xf3, 0x37, 0x28, 0x1a,
];
const KEY_LEDS: [u8; 32] = [
    0x4f, 0x38, 0xfb, 0xac, 0x10, 0x3a, 0x11, 0x63, 0xcf, 0xfc, 0x33, 0x4d, 0x98, 0x13, 0xbb, 0xc8,
    0xe7, 0xf7, 0xb0, 0xcb, 0x1f, 0x8a, 0x39, 0x34, 0xde, 0x2b, 0x53, 0x2f, 0x87, 0x1f, 0x7c, 0x62,
];
const REJOIN_KEY_LEDS: [u8; 32] = [
    0x59, 0x61, 0x0b, 0x1f, 0xf4, 0xa0, 0x41, 0xa2, 0x10, 0x78, 0x2a, 0x31, 0xd2, 0x56, 0xa3, 0xca,
    0xbe, 0x1c, 0xa4, 0x6c, 0x1e, 0x4a, 0x0d, 0x80, 0x6d, 0x8b, 0xce, 0xf6, 0x72, 0x50, 0x4a, 0xe7,
];
const LEVELS_KEY_LEDS: [u8; 32] = [
    0x9b, 0x5e, 0x5b, 0x29, 0xa4, 0x6d, 0xb2, 0x7c, 0x2e, 0x2c, 0xdf, 0x58, 0x81, 0x2d, 0xd1, 0x29,
    0x22, 0x66, 0x22, 0x7c, 0x2c, 0x1b, 0x62, 0x15, 0xf1, 0x34, 0xdf, 0x8e, 0xb1, 0xab, 0xc3, 0x17,
];
const SPI_KEY_LEDS: [u8; 32] = [
    0xb4, 0x95, 0x8c, 0x6b, 0xf4, 0x3e, 0x2e, 0x00, 0x88, 0x2f, 0xa3, 0x2f, 0x83, 0x9c, 0x25, 0xe6,
    0x61, 0x37, 0x82, 0x61, 0x5e, 0xeb, 0x77, 0x0e, 0x13, 0x7d, 0xc9, 0xea, 0x2d, 0xf7, 0x21, 0xc4,
];
const FIRST_KEY_LEDS: [u8; 32] = [
    0x61, 0x1b, 0x7f, 0xd7, 0x64, 0x70, 0x24, 0x8a, 0xed, 0xa0, 0x7b, 0x9f, 0x1d, 0x91, 0xe9, 0x02,
    0x51, 0xb9, 0x84, 0x15, 0xa9, 0x53, 0xf3, 0x70, 0x41, 0x8d, 0x45, 0x0f, 0x64, 0xd8, 0xa4, 0x67,
];
const UNDERGLOW: [u8; 32] = [
    0xd8, 0x52, 0x9f, 0x8a, 0x66, 0x80, 0x95, 0xaf, 0xf5, 0x6b, 0xd1, 0x34, 0x89, 0xfc, 0x62, 0xaf,
    0x9a, 0x1b, 0xe1, 0x98, 0x5d, 0x95, 0x00, 0x23, 0xbe, 0xb3, 0x4f, 0x05, 0x03, 0x59, 0x95, 0xb8,
];
const REJOIN_UNDERGLOW: [u8; 32] = [
    0x30, 0x90, 0x86, 0x82, 0x83, 0x03, 0x8e, 0x9b, 0xaa, 0x54, 0xb7, 0x77, 0x4c, 0x77, 0x4e, 0x5c,
    0xec, 0x9f, 0x74, 0xdc, 0x87, 0x3d, 0x73, 0x39, 0x50, 0x73, 0x8e, 0xa3, 0x3b, 0x86, 0x59, 0xb9,
];
const LEVELS_UNDERGLOW: [u8; 32] = [
    0x54, 0xdf, 0xfa, 0x1d, 0x2c, 0x7b, 0x76, 0xcc, 0x50, 0xb9, 0x56, 0xdf, 0x87, 0x98, 0x0a, 0x70,
    0x05, 0xe8, 0xba, 0xd6, 0xc1, 0x30, 0xd8, 0x29, 0xab, 0x57, 0xf8, 0xa0, 0x97, 0x85, 0x31, 0x59,
];
const SPI_UNDERGLOW: [u8; 32] = [
    0x72, 0x10, 0x20, 0x95, 0xe0, 0x50, 0x0c, 0xb4, 0x02, 0x23, 0xc1, 0x74, 0x0f, 0x7f, 0x15, 0xed,
    0x5b, 0x01, 0x57, 0xf1, 0x6f, 0x74, 0x55, 0x65, 0xe1, 0x4d, 0x49, 0x74, 0x05, 0xf9, 0x0d, 0x71,
];
const FIRST_UNDERGLOW: [u8; 32] = [
    0x6e, 0x4c, 0x89, 0xef, 0x7f, 0xbb, 0x1d, 0x8e, 0x6b, 0x3c, 0x82, 0x16, 0x2f, 0x27, 0x6c, 0xfb,
    0x7a, 0xb1, 0xf4, 0x4f, 0x19, 0x6f, 0x42, 0x0c, 0x10, 0xc4, 0x0d, 0x5a, 0x12, 0xa3, 0xdb, 0x8c,
];
const BRIGHT: [u8; 32] = [
    0x17, 0xbc, 0xcf, 0x53, 0x61, 0x38, 0x01, 0xee, 0xe0, 0x55, 0xf6, 0x92, 0x79, 0x1c, 0x4d, 0x1a,
    0x48, 0x86, 0xe7, 0xfa, 0x53, 0x5f, 0x95, 0xa2, 0x4f, 0xa6, 0x3c, 0x94, 0x31, 0xe4, 0x86, 0x05,
];
const REJOIN_BRIGHT: [u8; 32] = [
    0x24, 0x29, 0x67, 0xaf, 0x68, 0x20, 0x45, 0x98, 0xe5, 0xb2, 0x6a, 0xdb, 0x23, 0x20, 0x8f, 0x25,
    0xfb, 0x6f, 0xeb, 0x67, 0x27, 0xe2, 0xdd, 0xde, 0x59, 0x67, 0x64, 0xaf, 0xc2, 0x18, 0x52, 0xa3,
];
const LEVELS_BRIGHT: [u8; 32] = [
    0x0c, 0x63, 0xd2, 0xc3, 0xbe, 0xe1, 0xf0, 0x96, 0x71, 0xdb, 0x3c, 0x9d, 0x3f, 0x1c, 0xc6, 0xf8,
    0xa4, 0xcc, 0xd4, 0x05, 0x8b, 0x24, 0x92, 0xfc, 0x0e, 0x40, 0x3a, 0x5f, 0x68, 0xae, 0x3f, 0x1c,
];
const SUFFIX: [u8; 32] = [
    0x34, 0x24, 0xa6, 0xad, 0xab, 0x00, 0x4e, 0x1d, 0x4d, 0xa4, 0x20, 0x6c, 0xff, 0x89, 0x73, 0x44,
    0x2e, 0x43, 0xad, 0x02, 0x93, 0x0c, 0x99, 0xe3, 0x04, 0x72, 0xc6, 0x1c, 0x4e, 0x9c, 0x0a, 0x19,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Check,
    Stock,
    Keys,
    Previous,
    KeyLeds,
    Underglow,
    Bright,
}

impl Mode {
    pub const ALL: [Self; 7] = [
        Self::Check,
        Self::Stock,
        Self::Keys,
        Self::Previous,
        Self::KeyLeds,
        Self::Underglow,
        Self::Bright,
    ];

    pub fn len_bytes(self) -> usize {
        match self {
            Self::Keys | Self::Previous => KEYS_LEN,
            Self::KeyLeds | Self::Underglow | Self::Bright | Self::Stock | Self::Check => WINDOW,
        }
    }

    pub fn request(self, side: Side) -> [u8; 8] {
        tag(
            side,
            match self {
                Self::Check => *b"VERIFY-R",
                Self::Stock => *b"STOCK--R",
                Self::Keys => *b"KEYS---R",
                Self::Previous => *b"PRIOR--R",
                Self::KeyLeds => *b"KEYLED-R",
                Self::Underglow => *b"STRIP--R",
                Self::Bright => *b"BRIGHT-R",
            },
        )
    }

    pub fn confirm(self, side: Side) -> [u8; 8] {
        tag(
            side,
            match self {
                Self::Check => STOP,
                Self::Stock => *b"FORCE26R",
                Self::Keys => *b"TRIAL01R",
                Self::Previous => *b"PRIOR01R",
                Self::KeyLeds => *b"LIGHT01R",
                Self::Underglow => *b"STRIP04R",
                Self::Bright => *b"PWM255-R",
            },
        )
    }

    pub fn accepts(self, data: &[u8; WINDOW]) -> bool {
        Self::identify(Sha256::digest(data).into()) == Some(self)
    }

    fn identify(hash: [u8; 32]) -> Option<Self> {
        const TARGETS: &[([u8; 32], Mode)] = &[
            (STOCK, Mode::Stock),
            (KEYS, Mode::Keys),
            (PREVIOUS, Mode::Previous),
            (KEY_LEDS, Mode::KeyLeds),
            (UNDERGLOW, Mode::Underglow),
            (BRIGHT, Mode::Bright),
        ];
        Self::lookup(TARGETS, &hash)
    }

    fn lookup(images: &[([u8; 32], Self)], hash: &[u8; 32]) -> Option<Self> {
        images
            .iter()
            .find_map(|(digest, mode)| (digest == hash).then_some(*mode))
    }

    fn installed(hash: [u8; 32]) -> Option<Self> {
        const SOURCES: &[([u8; 32], Mode)] = &[
            (FIRST_KEYS, Mode::Keys),
            (SPI_KEYS, Mode::Keys),
            (LEVELS_KEYS, Mode::Keys),
            (FIRST_KEY_LEDS, Mode::KeyLeds),
            (SPI_KEY_LEDS, Mode::KeyLeds),
            (LEVELS_KEY_LEDS, Mode::KeyLeds),
            (FIRST_UNDERGLOW, Mode::Underglow),
            (SPI_UNDERGLOW, Mode::Underglow),
            (LEVELS_UNDERGLOW, Mode::Underglow),
            (LEVELS_BRIGHT, Mode::Bright),
            (REJOIN_KEYS, Mode::Keys),
            (REJOIN_KEY_LEDS, Mode::KeyLeds),
            (REJOIN_UNDERGLOW, Mode::Underglow),
            (REJOIN_BRIGHT, Mode::Bright),
        ];
        Self::lookup(SOURCES, &hash).or_else(|| Self::identify(hash))
    }

    fn can_replace(self, side: Side, hash: [u8; 32]) -> bool {
        let source = Self::installed(hash);
        if source == Some(self) && Self::identify(hash).is_none() {
            return true;
        }
        match self {
            Self::Stock => true,
            Self::Keys | Self::Previous => source.is_some() && source != Some(self),
            Self::KeyLeds => {
                matches!(source, Some(Self::Keys | Self::Underglow))
                    || (side == Side::Left && source == Some(Self::Stock))
            }
            Self::Underglow => matches!(source, Some(Self::KeyLeds | Self::Bright)),
            Self::Bright => source == Some(Self::Underglow) && hash != FIRST_UNDERGLOW,
            Self::Check => false,
        }
    }
}

pub struct Scanner<'a, B> {
    bus: &'a mut B,
    side: Side,
    offset: usize,
    hash: Sha256,
    prefix: [u8; 32],
}

impl<'a, B: Bus> Scanner<'a, B> {
    pub fn begin(bus: &'a mut B, side: Side) -> Result<Self, Error> {
        let mut info = inspect(bus, side);
        if info.fault.is_some() {
            return Err(Error::Transfer);
        }
        // The version comes from the seal and may be erased.
        info.info[3] = backup::LOADER[3];
        if info.info != backup::LOADER {
            return Err(Error::Layout);
        }
        Ok(Self::new(bus, side))
    }

    fn new(bus: &'a mut B, side: Side) -> Self {
        Self {
            bus,
            side,
            offset: 0,
            hash: Sha256::new(),
            prefix: [0; 32],
        }
    }

    pub fn read(&mut self, out: &mut [u8; BLOCK]) -> Result<(), Error> {
        if self.offset >= backup::SIZE {
            return Err(Error::Layout);
        }
        let addr = address(self.side);
        self.bus.write(addr, b"R")?;
        self.bus
            .write(addr, &region(BASE + self.offset as u32, BLOCK))?;
        self.bus.read_exact(addr, out)?;
        self.hash.update(&out[..]);
        self.offset += BLOCK;
        if self.offset == WINDOW {
            self.prefix = self.hash.finalize_reset().into();
        }
        Ok(())
    }

    fn intact_suffix(&self) -> bool {
        self.offset == backup::SIZE && self.hash.clone().finalize()[..] == SUFFIX
    }

    pub fn rewrite(self, mode: Mode, data: &[u8; WINDOW]) -> Result<Self, Error> {
        if !self.intact_suffix() || !mode.can_replace(self.side, self.prefix) {
            return Err(Error::Readback);
        }
        if !mode.accepts(data) {
            return Err(Error::Image);
        }
        let len = mode.len_bytes();
        program(self.bus, address(self.side), &data[..len], WINDOW)?;
        Ok(Self::new(self.bus, self.side))
    }

    pub fn finish(self, mode: Mode) -> Result<(), Error> {
        let matches = if mode == Mode::Check {
            Mode::installed(self.prefix).is_some()
        } else {
            Mode::identify(self.prefix) == Some(mode)
        };
        if !matches || !self.intact_suffix() {
            return Err(Error::Readback);
        }
        self.bus.write(address(self.side), b"F")
    }
}
