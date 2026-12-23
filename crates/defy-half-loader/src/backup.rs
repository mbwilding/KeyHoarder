use crate::{
    BASE, BLOCK, Error, Image, SEAL, address, region,
    survey::{self, Fault},
};
use dygma_protocol::Side;

pub(crate) const PACKAGE: usize = 220_928;
pub const SIZE: usize = PACKAGE.next_multiple_of(crate::PAGE);
pub const CHUNK: usize = BLOCK;
pub(crate) const LOADER: [u32; 11] = [
    0x4b534352, 1, 1, 0x01000000, BASE, BASE, 0x5100, 0x1fb000, 4096, 256, 1024,
];
const STOCK: [u8; SEAL] = [
    1, 0, 0, 0, 28, 0, 0, 0, 0x9c, 0x1a, 0x96, 0xac, 0, 0x60, 0, 0, 0xe4, 0x4e, 3, 0, 0x73, 0x68,
    0x73, 0x16, 0, 0, 0, 1,
];

pub struct Request {
    address: u8,
    offset: usize,
}

impl Request {
    pub fn address(&self) -> u8 {
        self.address
    }

    pub fn region(&self) -> [u8; 8] {
        region(BASE + self.offset as u32, CHUNK)
    }
}

pub trait Transport: survey::Transport {
    fn read_block(&mut self, request: Request, out: &mut [u8; CHUNK]) -> Result<(), Fault>;
}

pub struct StockReader<'a, T> {
    transport: &'a mut T,
    address: u8,
    offset: Result<usize, Fault>,
}

impl<'a, T: Transport> StockReader<'a, T> {
    pub fn open(transport: &'a mut T, side: Side) -> Result<Self, Fault> {
        let snapshot = survey::inspect(transport, side);
        if let Some(fault) = snapshot.fault {
            return Err(fault);
        }
        if snapshot.info != LOADER || snapshot.seal != STOCK {
            return Err(Fault::Layout);
        }
        Ok(Self {
            transport,
            address: address(side),
            offset: Ok(0),
        })
    }

    /// Returns the file offset of the block. A failed transfer ends this session.
    pub fn read_next(&mut self, out: &mut [u8; CHUNK]) -> Result<Option<usize>, Fault> {
        let offset = self.offset?;
        if offset == SIZE {
            return Ok(None);
        }
        let request = Request {
            address: self.address,
            offset,
        };
        self.offset = self.transport.read_block(request, out).and_then(|()| {
            if offset == 0 && out[..SEAL] != STOCK {
                return Err(Fault::Layout);
            }
            Ok(offset + CHUNK)
        });
        self.offset.map(|_| Some(offset))
    }
}

/// Compare the complete host capture with a separately obtained 2.6.0 reference.
pub fn verify<'a>(bytes: &'a [u8], reference: &[u8]) -> Result<Image<'a>, Error> {
    if bytes.len() != SIZE
        || bytes[..SEAL] != STOCK
        || bytes[..PACKAGE] != *reference
        || bytes[PACKAGE..].iter().any(|&value| value != 0xff)
    {
        return Err(Error::Readback);
    }
    Image::parse(&bytes[..PACKAGE])
}

pub mod pairing;

pub mod protocol {
    pub const PRODUCT: &str = "Defy stock capture";
    pub const HELLO: [u8; 8] = *b"DFY?260!";
    pub const READY: [u8; 8] = *b"DFY!260!";
    pub const SURVEY: [u8; 8] = *b"DFY?RF26";
    pub const START: [[u8; 8]; 2] = [*b"DFYL260!", *b"DFYR260!"];
    pub const END: [u8; 8] = *b"DFY-DONE";
    pub const STOP: [u8; 8] = *b"DFY-STOP";

    pub fn block(side: usize, index: usize) -> [u8; 8] {
        let mut command = START[side];
        command[4..].copy_from_slice(&(index as u32).to_le_bytes());
        command
    }
}
