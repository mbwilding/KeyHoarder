use super::{BASE, CHUNK, Fault, LOADER, Request, Side, StockReader, Transport};
use crate::PAGE;
use dygma_protocol::rf::Address;

const OFFSET: usize = LOADER[7] as usize - PAGE;
const _: () = assert!(BASE as usize + OFFSET == 0x1ff000);

pub struct Pairing {
    address: Option<Address>,
    pub blank_tail: bool,
}

impl Pairing {
    pub fn has_address(&self) -> bool {
        self.address.is_some()
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.has_address() && self.address == other.address
    }
}

pub fn inspect(transport: &mut impl Transport, side: Side) -> Result<Pairing, Fault> {
    #[cfg(not(feature = "keyhoarder-survey"))]
    let reader = StockReader::open(transport, side)?;
    #[cfg(feature = "keyhoarder-survey")]
    let reader = {
        let snapshot = crate::survey::inspect(transport, side);
        if let Some(fault) = snapshot.fault {
            return Err(fault);
        }
        let mut expected = LOADER;
        expected[3] = 0x00010000;
        if snapshot.info != expected || snapshot.program() != Some((expected[3], 11776, 0x57c84c85))
        {
            return Err(Fault::Layout);
        }
        StockReader {
            transport,
            address: crate::address(side),
            offset: Ok(0),
        }
    };
    let mut result = Pairing {
        address: None,
        blank_tail: true,
    };
    for index in 0..PAGE / CHUNK {
        let request = || Request {
            address: reader.address,
            offset: OFFSET + index * CHUNK,
        };
        let mut first = [0; CHUNK];
        let mut second = [255; CHUNK];
        reader.transport.read_block(request(), &mut first)?;
        reader.transport.read_block(request(), &mut second)?;
        if first != second {
            return Err(Fault::Data);
        }
        let tail = if index == 0 {
            result.address = Address::new(crate::word(&first, 0));
            &first[4..]
        } else {
            &first[..]
        };
        result.blank_tail &= tail.iter().all(|&b| b == 255);
    }
    Ok(result)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub present: [bool; 2],
    pub blank_tail: [bool; 2],
    pub same_address: bool,
}

impl Report {
    pub fn encode([left, right]: [Pairing; 2]) -> [u8; 8] {
        let flags = left.has_address() as u8
            | (right.has_address() as u8) << 1
            | (left.blank_tail as u8) << 2
            | (right.blank_tail as u8) << 3
            | (left.matches(&right) as u8) << 4;
        [b'D', b'F', b'Y', b'R', b'F', 1, flags, !flags]
    }

    pub fn decode(bytes: [u8; 8]) -> Option<Self> {
        let [b'D', b'F', b'Y', b'R', b'F', 1, flags, check] = bytes else {
            return None;
        };
        if check != !flags || flags >= 32 || (flags & 16 != 0 && flags & 3 != 3) {
            return None;
        }
        Some(Self {
            present: [flags & 1 != 0, flags & 2 != 0],
            blank_tail: [flags & 4 != 0, flags & 8 != 0],
            same_address: flags & 16 != 0,
        })
    }
}
