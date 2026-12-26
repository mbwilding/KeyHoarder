//! Installs any sealed scanner image over USB. The host drives one half at a time.
use crate::{
    BASE, BLOCK, Bus, Error, PAGE, SEAL, Side, address, backup, compare_block, inspect, region,
    sealed_length, starts_in, word, write_block,
};
use sha2::{Digest, Sha256};

#[cfg(all(feature = "host", not(target_os = "none")))]
pub mod client;

pub use crate::rescue::tag;

pub const PRODUCT: &str = "Defy update";
pub const HELLO: [u8; 8] = *b"DFYU?002";
pub const READY: [u8; 8] = *b"DFYU!002";
pub const INSTALL: [u8; 8] = *b"INSTAL-R";
pub const SAME: [u8; 8] = *b"SAME---R";
pub const WRITE: [u8; 8] = *b"WRITE--R";
pub const DONE: [u8; 8] = *b"DONE---R";
pub const FAILED: [u8; 8] = *b"FAILED-R";
/// The same length as a header, so every command arrives whole.
pub const FINISH: [u8; Header::LEN] = *b"FINISHED____________________________________";
pub const PAGE_SIZE: usize = PAGE;

pub fn page_tag(side: Side, index: u8) -> [u8; 8] {
    let mut command = tag(side, *b"PAGE-0-R");
    command[5] = index;
    command
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub side: Side,
    pub length: usize,
    /// SHA256 of the image padded to whole pages with erased bytes.
    pub digest: [u8; 32],
}

impl Header {
    pub const LEN: usize = 44;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let mut out = [0; Self::LEN];
        out[..8].copy_from_slice(&tag(self.side, INSTALL));
        out[8..12].copy_from_slice(&(self.length as u32).to_le_bytes());
        out[12..].copy_from_slice(&self.digest);
        out
    }

    pub fn decode(bytes: &[u8; Self::LEN]) -> Option<Self> {
        let side = [Side::Right, Side::Left]
            .into_iter()
            .find(|&side| bytes[..8] == tag(side, INSTALL))?;
        let length = word(bytes, 8) as usize;
        (length > PAGE && length <= backup::SIZE && length.is_multiple_of(BLOCK)).then(|| Self {
            side,
            length,
            digest: bytes[12..].try_into().unwrap(),
        })
    }

    pub fn span(&self) -> usize {
        self.length.next_multiple_of(PAGE)
    }
}

/// Reads one block per step so the caller can keep USB running.
pub struct Reader {
    hash: Sha256,
    offset: usize,
}

impl Reader {
    fn new(first: Option<&[u8; BLOCK]>) -> Self {
        let mut hash = Sha256::new();
        if let Some(block) = first {
            hash.update(block);
        }
        Self {
            hash,
            offset: first.map_or(0, |_| BLOCK),
        }
    }

    pub fn step(&mut self, bus: &mut impl Bus, header: &Header) -> Result<bool, Error> {
        if self.offset >= header.span() {
            return Ok(false);
        }
        let addr = address(header.side);
        let mut block = [0; BLOCK];
        bus.write(addr, b"R")?;
        bus.write(addr, &region(BASE + self.offset as u32, BLOCK))?;
        bus.read_exact(addr, &mut block)?;
        self.hash.update(block);
        self.offset += BLOCK;
        Ok(true)
    }

    pub fn matches(self, header: &Header) -> bool {
        self.offset == header.span() && self.hash.finalize()[..] == header.digest
    }
}

pub struct Install {
    header: Header,
    offset: usize,
    seal: [u8; BLOCK],
}

impl Install {
    /// Checks the loader. Nothing is erased before the first valid page arrives.
    pub fn begin(bus: &mut impl Bus, header: Header) -> Result<Self, Error> {
        let mut info = inspect(bus, header.side);
        // The version comes from the seal and may be erased.
        info.info[3] = backup::LOADER[3];
        if info.fault.is_some() || info.info != backup::LOADER {
            return Err(Error::Layout);
        }
        Ok(Self {
            header,
            offset: 0,
            seal: [0; BLOCK],
        })
    }

    pub fn installed(&self) -> Reader {
        Reader::new(None)
    }

    pub fn next(&self) -> Option<(u8, usize)> {
        let left = self.header.length - self.offset;
        (left > 0).then(|| ((self.offset / PAGE) as u8, left.min(PAGE)))
    }

    pub fn push(&mut self, bus: &mut impl Bus, page: &[u8]) -> Result<(), Error> {
        let expected = self.next().ok_or(Error::Image)?.1;
        let length = self.header.length;
        if page.len() != expected {
            return Err(Error::Image);
        }
        match self.offset {
            0 => {
                let program = sealed_length(page).ok_or(Error::Image)?;
                if program > length
                    || (PAGE + program).next_multiple_of(BLOCK) != length
                    || page[SEAL..].iter().any(|&x| x != 0)
                {
                    return Err(Error::Image);
                }
                self.seal.copy_from_slice(&page[..BLOCK]);
            }
            PAGE if !starts_in(page, length - PAGE) => return Err(Error::Image),
            _ => {}
        }
        let addr = address(self.header.side);
        bus.write(addr, b"E")?;
        bus.write(addr, &region(BASE + self.offset as u32, PAGE))?;
        let mut done = [0];
        bus.read_exact(addr, &mut done)?;
        if done != [1] {
            return Err(Error::Erase);
        }
        for block in page.as_chunks::<BLOCK>().0 {
            if self.offset == 0 {
                compare_block(bus, addr, 0, &[255; BLOCK])?;
            } else {
                write_block(bus, addr, BASE + self.offset as u32, block)?;
            }
            self.offset += BLOCK;
        }
        Ok(())
    }

    pub fn written(&self) -> Reader {
        Reader::new(Some(&self.seal))
    }

    /// The seal goes last so the loader never starts an incomplete program.
    pub fn seal(self, bus: &mut impl Bus, readback: Reader) -> Result<(), Error> {
        if self.offset != self.header.length || !readback.matches(&self.header) {
            return Err(Error::Readback);
        }
        let addr = address(self.header.side);
        write_block(bus, addr, BASE, &self.seal)?;
        compare_block(bus, addr, 0, &self.seal)?;
        validate(bus, self.header.side)
    }
}

/// Asks the loader whether it would start the installed program.
pub fn validate(bus: &mut impl Bus, side: Side) -> Result<(), Error> {
    let addr = address(side);
    bus.write(addr, b"V")?;
    let mut done = [0];
    bus.read_exact(addr, &mut done)?;
    if done != [1] {
        return Err(Error::Validate);
    }
    Ok(())
}

pub fn launch(bus: &mut impl Bus, side: Side) -> Result<(), Error> {
    bus.write(address(side), b"F")
}
