use super::{LEVEL, Link, Pairing, Step, word};
use crate::ble_host::bonds::{Bonds, COUNT, Error, MAX_PEER};
use embedded_storage_async::nor_flash::NorFlash;
use zeroize::Zeroizing;

pub const PARAMETERS: [u8; 5] = [0x27, 16, 16, 1, 2];
const FORMAT: u8 = 2;
const FIXED: u8 = 3;
const HEADER: usize = 2 + 17 + 23;
pub const MAX_ATTRIBUTES: usize = MAX_PEER - HEADER;

pub struct Bonding {
    slot: u8,
    pairing: Pairing,
}

pub struct Pending {
    refresh: bool,
    slot: u8,
    record: Zeroizing<[u8; MAX_PEER]>,
}

pub struct Peer<'a> {
    encryption: &'a [u8; 17],
    identity: &'a [u8; 23],
    attributes: &'a [u8],
}

fn stable(address: &[u8]) -> bool {
    match address {
        [0, bytes @ ..] => bytes != [0; 6] && bytes != [0xff; 6],
        [2, bytes @ .., high] => {
            high & 0xc0 == 0xc0
                && !(bytes == [0; 5] && *high == 0xc0)
                && !(bytes == [0xff; 5] && *high == 0xff)
        }
        _ => false,
    }
}

impl Bonding {
    pub fn connected(mut self, handle: u16, data: &[u8]) -> Option<Self> {
        if self.pairing.handle.is_some()
            || !event(handle, data)
            || word(data, 0)? != 0x10
            || data.len() < 25
            || data[15] != 1
        {
            return None;
        }
        self.pairing.handle = Some(handle);
        let addr = data[8..].first_chunk::<7>()?;
        self.pairing.fixed_address = stable(addr).then_some(*addr);
        Some(self)
    }

    pub fn start(store: &Bonds, slot: u8) -> Result<Self, Error> {
        if usize::from(slot) >= COUNT {
            return Err(Error::Slot);
        }
        if store.peer_at(usize::from(slot)).is_some() {
            return Err(Error::Occupied);
        }
        Ok(Self {
            slot,
            pairing: Pairing::default(),
        })
    }

    pub fn receive(&mut self, link: &Link, data: &[u8]) -> Step {
        self.pairing.advance(link, data, true)
    }

    pub fn submitted(&mut self) -> bool {
        self.pairing.submitted()
    }

    pub fn finish(
        self,
        link: Link,
        encryption: &[u8; 17],
        identity: &[u8; 23],
    ) -> Option<(Link, Pending)> {
        let fixed = self.pairing.fixed_address;
        let link = self.pairing.authorise(link)?;
        let mut record = Zeroizing::new([0; MAX_PEER]);
        record[1] = self.slot;
        record[2..19].copy_from_slice(encryption);
        if let Some(addr) = fixed {
            if identity != &[0; 23] {
                return None;
            }
            record[0] = FIXED;
            record[35..HEADER].copy_from_slice(&addr);
        } else {
            record[0] = FORMAT;
            record[19..HEADER].copy_from_slice(identity);
        }
        Peer::new(record[0], encryption, record[19..].first_chunk()?, &[])?;
        Some((
            link,
            Pending {
                refresh: false,
                slot: self.slot,
                record,
            },
        ))
    }
}

impl Pending {
    pub async fn save(
        mut self,
        store: &mut Bonds,
        flash: &mut impl NorFlash,
        attributes: &[u8],
    ) -> Result<(), Error> {
        if attributes.is_empty() || attributes.len() > MAX_ATTRIBUTES {
            return Err(Error::Length);
        }
        let end = HEADER + attributes.len();
        self.record[HEADER..end].copy_from_slice(attributes);
        let current = store.peer_at(usize::from(self.slot));
        if self.refresh {
            if current.and_then(|p| p.get(..HEADER)) != Some(&self.record[..HEADER]) {
                return Err(Error::Slot);
            }
        } else if current.is_some() {
            return Err(Error::Occupied);
        }
        store.commit(flash, self.slot, &self.record[..end]).await
    }
}

impl<'a> Peer<'a> {
    fn new(
        format: u8,
        encryption: &'a [u8; 17],
        identity: &'a [u8; 23],
        attributes: &'a [u8],
    ) -> Option<Self> {
        let address = &identity[16..];
        if encryption[16] != (16 << 2 | 3)
            || encryption[..16] == [0; 16]
            || !matches!(format, FORMAT | FIXED)
            || (identity[..16] == [0; 16]) != (format == FIXED)
            || !stable(address)
        {
            return None;
        }
        Some(Self {
            encryption,
            identity,
            attributes,
        })
    }

    pub fn load(store: &'a Bonds) -> Result<Self, Error> {
        Self::at(store, store.selected())
    }

    pub fn at(store: &'a Bonds, slot: u8) -> Result<Self, Error> {
        let raw = store.peer_at(usize::from(slot)).ok_or(Error::Slot)?;
        if raw.len() <= HEADER || raw[1] != slot {
            return Err(Error::Format);
        }
        Self::new(
            raw[0],
            raw[2..].first_chunk().unwrap(),
            raw[19..].first_chunk().unwrap(),
            &raw[HEADER..],
        )
        .ok_or(Error::Format)
    }

    pub fn attributes(&self) -> &[u8] {
        self.attributes
    }

    pub fn refresh(store: &Bonds, slot: u8) -> Result<Pending, Error> {
        Peer::at(store, slot)?;
        let mut record = Zeroizing::new([0; MAX_PEER]);
        record[..HEADER]
            .copy_from_slice(&store.peer_at(usize::from(slot)).ok_or(Error::Slot)?[..HEADER]);
        Ok(Pending {
            refresh: true,
            slot,
            record,
        })
    }

    pub fn identity(&self) -> &[u8; 23] {
        self.identity
    }

    pub fn has_irk(&self) -> bool {
        self.identity[..16] != [0; 16]
    }

    fn matches(&self, address: &[u8]) -> bool {
        address.len() == 7
            && (address[0] & 1 == 0 || self.has_irk())
            && address[0] & !1 == self.identity[16]
            && address[1..] == self.identity[17..]
    }

    pub fn reconnect(&self, link: &Link, connected: &[u8]) -> Option<Reconnect<'_>> {
        if link.closed
            || link.encrypted
            || !event(link.handle, connected)
            || word(connected, 0)? != 0x10
            || connected.len() < 25
            || connected[15] != 1
            || !self.matches(&connected[8..15])
        {
            return None;
        }
        Some(Reconnect {
            handle: link.handle,
            peer: self,
            state: State::Waiting,
        })
    }
}

fn event(handle: u16, bytes: &[u8]) -> bool {
    word(bytes, 4) == Some(handle) && word(bytes, 2).map(usize::from) == Some(bytes.len())
}

enum State {
    Waiting,
    Replied,
    Encrypted,
    Rejected,
}

pub struct Reconnect<'a> {
    handle: u16,
    peer: &'a Peer<'a>,
    state: State,
}

impl Reconnect<'_> {
    pub fn receive(&mut self, data: &[u8], reply: impl FnOnce(u16, &[u8; 17]) -> bool) -> Step {
        if event(self.handle, data) && matches!(self.state, State::Waiting | State::Replied) {
            match word(data, 0) {
                Some(0x14)
                    if matches!(self.state, State::Waiting)
                        && data.len() >= 27
                        && self.peer.matches(&data[8..15])
                        && data[16..26] == [0; 10]
                        && data[26] == 1
                        && reply(self.handle, self.peer.encryption) =>
                {
                    self.state = State::Replied;
                    return Step::Waiting;
                }
                Some(super::super::SECURITY)
                    if matches!(self.state, State::Replied)
                        && data.get(8..10) == Some(&[LEVEL, 16]) =>
                {
                    self.state = State::Encrypted;
                    return Step::Ready;
                }
                Some(0x21 | 0x23 | 0x52 | super::super::MTU_REQUEST) => return Step::Forward,
                _ => (),
            }
        }
        self.state = State::Rejected;
        Step::Reject
    }

    pub fn authorise(self, mut link: Link) -> Option<Link> {
        if !matches!(self.state, State::Encrypted)
            || link.closed
            || link.encrypted
            || link.handle != self.handle
        {
            return None;
        }
        link.encrypted = true;
        link.secure_only = true;
        Some(link)
    }
}
