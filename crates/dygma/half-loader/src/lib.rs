#![no_std]
#![forbid(unsafe_code)]

pub mod backup;
#[cfg(all(
    feature = "rescue",
    any(not(target_os = "none"), feature = "paged-recovery")
))]
pub mod paged;
#[cfg(all(feature = "host", not(target_os = "none")))]
pub mod receiver;
#[cfg(feature = "rescue")]
pub mod rescue;
pub mod survey;
#[cfg(feature = "rescue")]
pub mod update;

use dygma_protocol::Side;
pub use dygma_protocol::WIRED_SCANNER;
use settings_store::crc32;

const SEAL: usize = 28;
const PAGE: usize = 4096;
const BLOCK: usize = 256;
const BASE: u32 = 0x5000;
const PROGRAM: u32 = BASE + PAGE as u32;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Image,
    Layout,
    Transfer,
    Erase,
    Write,
    Validate,
    Readback,
}

pub struct Image<'a>(&'a [u8]);

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// The program length in a valid seal.
fn sealed_length(bytes: &[u8]) -> Option<usize> {
    let mut seal: [u8; SEAL] = bytes.get(..SEAL)?.try_into().unwrap();
    let expected = word(&seal, 8);
    seal[8..12].fill(0);
    let len = word(&seal, 16) as usize;
    (word(&seal, 0) == 1
        && word(&seal, 4) == SEAL as u32
        && crc32(&seal) == expected
        && word(&seal, 12) == PROGRAM
        && len >= 0x108)
        .then_some(len)
}

/// Whether the program's stack and reset vectors are usable.
fn starts_in(program: &[u8], len: usize) -> bool {
    if program.len() < 0x108 {
        return false;
    }
    let sp = word(program, 0x100);
    let reset = word(program, 0x104);
    let start = 0x1000_0000 + PROGRAM;
    sp.is_multiple_of(8)
        && (0x2000_0008..=0x2004_2000).contains(&sp)
        && reset & 1 == 1
        && reset >= start + 0x108
        && ((reset - start) as usize) < len
}

impl<'a> Image<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let len = sealed_length(bytes).ok_or(Error::Image)?;
        if len > bytes.len().saturating_sub(PAGE)
            || !bytes.len().is_multiple_of(BLOCK)
            || bytes.len() - PAGE - len >= BLOCK
            || bytes[SEAL..PAGE]
                .iter()
                .chain(&bytes[PAGE + len..])
                .any(|&x| x != 0)
            || crc32(&bytes[PAGE..PAGE + len]) != word(bytes, 20)
            || !starts_in(&bytes[PAGE..], len)
        {
            return Err(Error::Image);
        }
        Ok(Self(bytes))
    }
}

pub trait Bus {
    fn write(&mut self, address: u8, data: &[u8]) -> Result<(), Error>;
    fn read_exact(&mut self, address: u8, data: &mut [u8]) -> Result<(), Error>;
}

const fn region(addr: u32, len: usize) -> [u8; 8] {
    ((addr as u64) | ((len as u64) << 32)).to_le_bytes()
}

#[derive(Debug)]
pub struct Probe {
    pub device: u32,
    pub loader: u32,
    pub hardware: u32,
    pub available: u32,
    pub installed_seal: [u8; SEAL],
}

fn address(side: Side) -> u8 {
    match side {
        Side::Left => 0x5a,
        Side::Right => 0x5b,
    }
}

fn layout_matches(info: &[u8; survey::INFO]) -> bool {
    if word(info, 24) != PROGRAM {
        // Word 3 comes from the installed program seal, even after an interrupted erase.
        return [word(info, 0), word(info, 4), word(info, 8)] == [0x4b534352, 1, 1]
            && [BASE, BASE, 0x5100, 0x1fb000, 4096, 256, 1024]
                .iter()
                .enumerate()
                .all(|(i, &v)| word(info, 16 + i * 4) == v);
    }
    word(info, 16) == BASE
        && word(info, 20) == BASE
        && word(info, 28) >= PAGE as u32
        && word(info, 32) == PAGE as u32
        && word(info, 36) == BLOCK as u32
        && word(info, 40) >= BLOCK as u32
}

fn inspect(bus: &mut impl Bus, side: Side) -> survey::Snapshot {
    use survey::{Fault, Operation, Transport};
    struct Adapter<'a, B>(&'a mut B);
    impl<B: Bus> Transport for Adapter<'_, B> {
        fn transact(&mut self, addr: u8, op: Operation<'_>) -> Result<(), Fault> {
            match op {
                Operation::ReadInfo(out) => self.0.read_exact(addr, out),
                Operation::ReadSeal(out) => self.0.read_exact(addr, out),
                _ => self.0.write(addr, op.command().unwrap()),
            }
            .map_err(|_| Fault::Transfer)
        }
    }
    survey::inspect(&mut Adapter(bus), side)
}

pub fn probe(bus: &mut impl Bus, side: Side) -> Result<Probe, Error> {
    let result = inspect(bus, side);
    use survey::Fault;
    match result.fault {
        Some(Fault::Layout) => Err(Error::Layout),
        Some(_) => Err(Error::Transfer),
        None => Ok(Probe {
            device: result.info[0],
            loader: result.info[1],
            hardware: result.info[2],
            available: result.info[7],
            installed_seal: result.seal,
        }),
    }
}

fn checked_span(info: &Probe, image: &Image<'_>) -> Result<usize, Error> {
    let span = u32::try_from(image.0.len())
        .ok()
        .and_then(|n| n.checked_next_multiple_of(PAGE as u32))
        .ok_or(Error::Layout)?;
    if span > info.available || span > dygma_protocol::rf::HALF_ADDRESS_OFFSET - BASE {
        return Err(Error::Layout);
    }
    Ok(span as usize)
}

fn compare_block(
    bus: &mut impl Bus,
    addr: u8,
    offset: usize,
    expected: &[u8],
) -> Result<(), Error> {
    let mut readback = [0; BLOCK];
    bus.write(addr, b"R")?;
    bus.write(addr, &region(BASE + offset as u32, BLOCK))?;
    bus.read_exact(addr, &mut readback)?;
    if readback != expected {
        return Err(Error::Readback);
    }
    Ok(())
}

fn compare_blocks(
    bus: &mut impl Bus,
    addr: u8,
    bytes: &[u8],
    range: core::ops::Range<usize>,
) -> Result<(), Error> {
    for offset in range.step_by(BLOCK) {
        let expected = bytes.get(offset..offset + BLOCK).unwrap_or(&[255; BLOCK]);
        compare_block(bus, addr, offset, expected)?;
    }
    Ok(())
}

/// Rehearse a byte comparison without erasing, programming or jumping.
pub fn verify_installed(bus: &mut impl Bus, side: Side, image: &Image<'_>) -> Result<(), Error> {
    let info = probe(bus, side)?;
    checked_span(&info, image)?;
    if info.installed_seal != image.0[..SEAL] {
        return Err(Error::Readback);
    }
    compare_blocks(bus, address(side), image.0, 0..image.0.len())
}

fn write_block(bus: &mut impl Bus, addr: u8, at: u32, block: &[u8; BLOCK]) -> Result<(), Error> {
    bus.write(addr, b"W")?;
    bus.write(addr, &region(at, BLOCK))?;
    bus.write(addr, block)?;
    let mut sum = [0; 4];
    bus.read_exact(addr, &mut sum)?;
    if u32::from_le_bytes(sum) != crc32(block) {
        return Err(Error::Write);
    }
    Ok(())
}

/// Rehearse the 2.6.0 loader contract. No physical transport is provided.
pub fn restore(bus: &mut impl Bus, side: Side, image: &Image<'_>) -> Result<(), Error> {
    let addr = address(side);
    let span = checked_span(&probe(bus, side)?, image)?;
    program(bus, addr, image.0, span)?;
    bus.write(addr, b"J")?;
    bus.write(addr, &image.0[12..16])
}

fn program(bus: &mut impl Bus, addr: u8, bytes: &[u8], span: usize) -> Result<(), Error> {
    let mut done = [0];
    let blocks = bytes.as_chunks::<BLOCK>().0;
    for (i, block) in blocks.iter().enumerate() {
        let offset = (i * BLOCK) as u32;
        let at = BASE + offset;
        if offset.is_multiple_of(PAGE as u32) {
            bus.write(addr, b"E")?;
            bus.write(addr, &region(at, PAGE))?;
            bus.read_exact(addr, &mut done)?;
            if done != [1] {
                return Err(Error::Erase);
            }
        }
        if i == 0 {
            // Bazecor decides whether to skip a side using only the seal's program CRC.
            compare_block(bus, addr, 0, &[255; BLOCK])?;
        } else {
            write_block(bus, addr, at, block)?;
        }
    }
    compare_blocks(bus, addr, bytes, BLOCK..span)?;
    write_block(bus, addr, BASE, &blocks[0])?;
    compare_block(bus, addr, 0, &blocks[0])?;
    bus.write(addr, b"V")?;
    bus.read_exact(addr, &mut done)?;
    if done != [1] {
        return Err(Error::Validate);
    }
    Ok(())
}
