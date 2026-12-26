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
    pub gateway_matches: Option<[bool; 2]>,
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

    pub fn with_gateway(pair: [Pairing; 2], device_addr: u32) -> Option<[u8; 8]> {
        let gateway = suggested_address(device_addr)?;
        let left = pair[0].address == Some(gateway);
        let right = pair[1].address == Some(gateway);
        let mut frame = Self::encode(pair);
        frame[5] = 2;
        frame[6] |= (left as u8) << 5 | (right as u8) << 6;
        frame[7] = !frame[6];
        Some(frame)
    }

    pub fn decode(bytes: [u8; 8]) -> Option<Self> {
        let [b'D', b'F', b'Y', b'R', b'F', version, flags, check] = bytes else {
            return None;
        };
        let same_address = flags & 16 != 0;
        let matches = flags >> 5;
        let gateway_matches = match version {
            1 if matches == 0 => None,
            2 if matches < 4
                && matches & flags == matches
                && (!same_address || matches == 0 || matches == 3)
                && (same_address || matches != 3) =>
            {
                Some([matches & 1 != 0, matches & 2 != 0])
            }
            _ => return None,
        };
        if check != !flags || (same_address && flags & 3 != 3) {
            return None;
        }
        Some(Self {
            present: [flags & 1 != 0, flags & 2 != 0],
            blank_tail: [flags & 4 != 0, flags & 8 != 0],
            same_address,
            gateway_matches,
        })
    }
}

// The Defy 2.6.0 gateway derives the pairing address from FICR.DEVICEADDR[0].
fn suggested_address(word: u32) -> Option<Address> {
    Address::new(match word >> 24 {
        0x55 | 0xaa => word ^ 0xc000_0000,
        _ => word,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_prefixes_and_invalid_words() {
        for top in 0..=255u32 {
            let expected = match top {
                0x55 => 0x95,
                0xaa => 0x6a,
                _ => top,
            };
            for low in [0, 0x123456, 0xffffff] {
                assert_eq!(
                    suggested_address(top << 24 | low),
                    Address::new(expected << 24 | low)
                );
            }
        }
        for invalid in [0, u32::MAX] {
            let empty = || Pairing {
                address: None,
                blank_tail: true,
            };
            assert!(Report::with_gateway([empty(), empty()], invalid).is_none());
        }
    }

    #[test]
    fn only_possible_gateway_reports_decode() {
        let mut possible = [false; 256];
        for a in 0..4 {
            for b in 0..4 {
                for tails in 0..4 {
                    let pair = [a, b].map(Address::new);
                    let blank_tail = [tails & 1 != 0, tails & 2 != 0];
                    let halves = [0, 1].map(|i| Pairing {
                        address: pair[i],
                        blank_tail: blank_tail[i],
                    });
                    let frame = Report::with_gateway(halves, 1).unwrap();
                    possible[frame[6] as usize] = true;
                    assert_eq!(
                        Report::decode(frame),
                        Some(Report {
                            present: [a != 0, b != 0],
                            blank_tail,
                            same_address: a != 0 && a == b,
                            gateway_matches: Some([a == 1, b == 1]),
                        })
                    );
                    for bit in 0..64 {
                        let mut damaged = frame;
                        damaged[bit / 8] ^= 1 << (bit % 8);
                        assert!(Report::decode(damaged).is_none());
                    }
                }
            }
        }
        for flags in 0..=255u8 {
            let mut frame = *b"DFYRF\x02\0\0";
            frame[6..].copy_from_slice(&[flags, !flags]);
            assert_eq!(Report::decode(frame).is_some(), possible[flags as usize]);
        }
    }
}
