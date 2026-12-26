#![no_std]

const RF: usize = 0x27000;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Forwarding,
    Vector(usize),
    Directory(&'static str),
    Marker(&'static str),
    Slot(&'static str, usize),
}

// IRQ number, Thumb vector and the branch to the release handler.
const ROUTES: [(usize, u32, u32); 3] = [
    (1, 0x28779, 0xbbc6_f002),
    (26, 0x2877d, 0xb98c_f000),
    (25, 0x28781, 0xb96c_f003),
];

const DIRECTORY: usize = 0x27200 - RF;

struct Table {
    address: usize,
    mark: &'static str,
    functions: &'static [u32],
}

const TABLES: [Table; 4] = [
    Table {
        address: 0x2cbe0,
        mark: "RFHDEV_API",
        functions: &[0x27421],
    },
    Table {
        address: 0x2cab4,
        mark: "BUFFER_API",
        functions: &[
            0x274cd, 0x274d1, 0x2741d, 0x27419, 0x274d5, 0x274dd, 0x27d3b, 0x27ce7, 0x2753b,
        ],
    },
    Table {
        address: 0x2cb10,
        mark: "CRC32_API",
        functions: &[0x27ac5],
    },
    Table {
        address: 0x2cb8c,
        mark: "RFGW_API",
        functions: &[
            0x27e95, 0x27365, 0x27371, 0x273a1, 0x27da1, 0x27b85, 0x27df5, 0x27bd1, 0x28429,
            0x27451, 0x273e5, 0x27c2d, 0x27d45, 0x278d9, 0x2765d, 0x27909, 0x28379,
        ],
    },
];

pub fn verify(image: &[u8]) -> Result<(), Error> {
    for (line, vector, branch) in ROUTES {
        let at = (16 + line) * 4;
        let entry = (vector as usize & !1) - RF;
        if image.get(at..at + 4) != Some(&vector.to_le_bytes())
            || image.get(entry..entry + 4) != Some(&branch.to_le_bytes())
        {
            return Err(Error::Vector(line));
        }
    }
    for (index, table) in TABLES.iter().enumerate() {
        let position = DIRECTORY + 4 * index;
        if image.get(position..position + 4) != Some(&(table.address as u32).to_le_bytes()) {
            return Err(Error::Directory(table.mark));
        }
        let offset = table.address - RF;
        let mut mark = [0; 16];
        mark[..table.mark.len()].copy_from_slice(table.mark.as_bytes());
        if image.get(offset..offset + 16) != Some(&mark) {
            return Err(Error::Marker(table.mark));
        }
        for (slot, &expected) in table.functions.iter().enumerate() {
            let at = offset + 16 + slot * 4;
            if image.get(at..at + 4) != Some(&expected.to_le_bytes()) {
                return Err(Error::Slot(table.mark, slot));
            }
        }
    }

    Ok(())
}

#[repr(C)]
pub struct Config {
    pub start: Option<extern "C" fn()>,
    pub stop: Option<extern "C" fn()>,
    pub allocate: Option<unsafe extern "C" fn(*mut u8) -> u32>,
    pub postpone: Option<extern "C" fn()>,
    pub millis: Option<extern "C" fn() -> u32>,
}

type Callback = extern "C" fn(u32);
type Transfer = unsafe extern "C" fn(u32, *mut u8, u16) -> u32;
type Count = unsafe extern "C" fn(u32, *mut u16) -> u32;

#[repr(C)]
pub struct Gateway {
    pub init_host: unsafe extern "C" fn() -> u32,
    pub connected: unsafe extern "C" fn(Callback),
    pub disconnected: unsafe extern "C" fn(Callback),
    pub suggest_address: unsafe extern "C" fn() -> u32,
    pub set_power: unsafe extern "C" fn(u32) -> u32,
    pub power: unsafe extern "C" fn() -> u32,
    pub set_address: unsafe extern "C" fn(u32) -> u32,
    pub address: unsafe extern "C" fn() -> u32,
    pub enable: unsafe extern "C" fn() -> u32,
    pub disable: unsafe extern "C" fn() -> u32,
    pub open: unsafe extern "C" fn(u32) -> u32,
    pub send: Transfer,
    pub receive: Transfer,
    pub receive_buffer: unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> u32,
    pub free: Count,
    pub used: Count,
    pub poll: unsafe extern "C" fn(),
}

pub struct Api {
    pub init: unsafe extern "C" fn(*const Config) -> u32,
    pub gateway: Gateway,
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
impl Api {
    /// # Safety
    /// The pinned 2.6.0 RF image must occupy readable executable flash at 0x27000.
    /// VTOR and the two forwarding words at 0x20000000 must be readable and stable.
    /// Calls require exclusive peripheral ownership and the vendor initialisation order.
    pub unsafe fn bind() -> Result<Self, Error> {
        const _: () = assert!(size_of::<Config>() == 20 && size_of::<Gateway>() == 17 * 4);
        let read = |at: usize| unsafe { core::ptr::read_volatile(at as *const u32) as usize };
        match read(0xe000_ed08) {
            RF => (),
            0 if read(0x2000_0000) == 0x1000 && read(0x2000_0004) == RF => (),
            _ => return Err(Error::Forwarding),
        }
        verify(unsafe { core::slice::from_raw_parts(RF as *const u8, 0x7000) })?;
        Ok(Self {
            init: unsafe { core::ptr::read((TABLES[0].address + 16) as *const _) },
            gateway: unsafe { core::ptr::read((TABLES[3].address + 16) as *const _) },
        })
    }
}

mod host;
pub use host::Host;
mod radio;
pub use radio::{Radio, StartError, Stopping};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_every_declared_slot_and_rejects_truncation() {
        let mut bytes = [0xff; 0x5cd0];
        for (line, vector, branch) in ROUTES {
            let at = (16 + line) * 4;
            let entry = (vector as usize & !1) - RF;
            bytes[at..at + 4].copy_from_slice(&vector.to_le_bytes());
            bytes[entry..entry + 4].copy_from_slice(&branch.to_le_bytes());
        }
        let mut checked = 0;
        for (index, table) in TABLES.iter().enumerate() {
            let at = DIRECTORY + index * 4;
            bytes[at..at + 4].copy_from_slice(&(table.address as u32).to_le_bytes());
            let at = table.address - RF;
            bytes[at..at + 16].fill(0);
            bytes[at..at + table.mark.len()].copy_from_slice(table.mark.as_bytes());
            for (i, entry) in table.functions.iter().enumerate() {
                assert_eq!(entry & 1, 1);
                assert!((RF + 0x210..0x2cab4).contains(&(*entry as usize - 1)));
                let slot = at + 16 + 4 * i;
                bytes[slot..slot + 4].copy_from_slice(&entry.to_le_bytes());
                checked += 1;
            }
        }
        assert_eq!(checked, 28);
        verify(&bytes).unwrap();
        for (line, vector, _) in ROUTES {
            for start in [(16 + line) * 4, (vector as usize & !1) - RF] {
                for offset in start..start + 4 {
                    assert!(matches!(verify(&bytes[..offset]), Err(Error::Vector(_))));
                    bytes[offset] ^= 1;
                    assert_eq!(verify(&bytes), Err(Error::Vector(line)));
                    bytes[offset] ^= 1;
                }
            }
        }
        for (index, table) in TABLES.iter().enumerate() {
            let at = table.address - RF;
            let end = at + 16 + table.functions.len() * 4;
            assert!(verify(&bytes[..end - 1]).is_err());
            for position in (at..end).chain([DIRECTORY + index * 4]) {
                bytes[position] ^= 1;
                assert!(verify(&bytes).is_err());
                bytes[position] ^= 1;
            }
        }
    }
}
