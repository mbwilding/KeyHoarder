//! Append only RF address storage. The board must supply a verified storage backend.
use crate::Half;
use dygma_protocol::rf::Address;

pub type Sector = [u8; 4096];
const PAGE: usize = 256;
const TAG: u32 = u32::from_le_bytes(*b"KHR1");

#[derive(Debug, PartialEq)]
pub enum Error {
    ForeignData,
    Full,
    Program,
    Readback,
}

pub struct Update {
    pub offset: usize,
    pub page: [u8; PAGE],
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn erased(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| b == 255)
}

fn encode(base: u32, address: Address) -> [u8; PAGE] {
    let mut page = [255; PAGE];
    for (chunk, value) in
        page.as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip([TAG, base, word(address.bytes())])
    {
        chunk[..4].copy_from_slice(&value.to_le_bytes());
        chunk[4..].copy_from_slice(&(!value).to_le_bytes());
    }
    page
}

fn inspect(sector: &Sector) -> Result<(Option<Address>, usize), Error> {
    if !erased(&sector[4..PAGE]) {
        return Err(Error::ForeignData);
    }
    let base = word(sector);
    let mut current = Address::new(base);
    let mut next = PAGE;
    for (i, page) in sector.as_chunks::<PAGE>().0.iter().enumerate().skip(1) {
        if erased(page) {
            continue;
        }
        let a = word(&page[16..]);
        let inv = word(&page[20..]);
        if i * PAGE != next || !erased(&page[24..]) || a | inv != u32::MAX {
            return Err(Error::ForeignData);
        }
        let mut complete = true;
        for (chunk, expected) in page.as_chunks::<8>().0.iter().zip([TAG, base]) {
            let value = word(chunk);
            let complement = word(&chunk[4..]);
            if value & expected != expected || complement & !expected != !expected {
                return Err(Error::ForeignData);
            }
            complete &= value == expected && complement == !expected;
        }
        if complete && a == !inv {
            current = Some(Address::new(a).ok_or(Error::ForeignData)?);
        }
        next += PAGE;
    }
    Ok((current, next))
}

pub fn load(sector: &Sector) -> Result<Option<Address>, Error> {
    Ok(inspect(sector)?.0)
}

pub fn plan(sector: &Sector, half: &Half, address: Address) -> Result<Option<Update>, Error> {
    let (current, offset) = inspect(sector)?;
    if !half.online() || half.rf_address() != Some(address) || current == Some(address) {
        return Ok(None);
    }
    if offset == sector.len() {
        return Err(Error::Full);
    }
    Ok(Some(Update {
        offset,
        page: encode(word(sector), address),
    }))
}

pub trait Storage {
    fn sector(&self) -> &Sector;
    fn program(&mut self, update: &Update) -> Result<(), Error>;
}

impl Half {
    pub fn from_pairing_sector(side: dygma_protocol::Side, sector: &Sector) -> Result<Self, Error> {
        let mut half = Self::new(side);
        half.address = load(sector)?;
        Ok(half)
    }

    /// Call at an idle cable boundary. A failed write requires another pairing request.
    pub fn save_pairing(&mut self, storage: &mut impl Storage) -> Result<bool, Error> {
        if !self.pairing_received || !self.online() || !matches!(self.step, crate::Step::Idle) {
            return Ok(false);
        }
        self.pairing_received = false;
        let Some(address) = self.rf_address() else {
            return Ok(false);
        };
        let Some(update) = plan(storage.sector(), self, address)? else {
            return Ok(false);
        };
        let base = word(storage.sector());
        storage.program(&update)?;
        let sector = storage.sector();
        if word(sector) != base
            || sector[update.offset..update.offset + PAGE] != update.page
            || load(sector)? != Some(address)
        {
            return Err(Error::Readback);
        }
        Ok(true)
    }
}
