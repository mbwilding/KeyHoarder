use super::{LEVEL, Link, Pairing, Step, word};
use embedded_storage_async::nor_flash::NorFlash;
use keyboard_bluetooth::bonds::{Bonds, COUNT, Error, MAX_PEER};
use zeroize::Zeroizing;

pub const PARAMETERS: [u8; 5] = [super::NO_IO | super::LESC | 1, 16, 16, 1, 2];
const JUST_WORKS_KEY: u8 = 16 << 2 | 1;
const AUTHENTICATED_KEY: u8 = JUST_WORKS_KEY | 2;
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

pub fn local_address(mut base: [u8; 7], slot: u8) -> Option<[u8; 7]> {
    if usize::from(slot) >= COUNT || base[0] != 2 || !stable(&base) {
        return None;
    }
    base[1] ^= slot;
    if !stable(&base) {
        base[1] ^= 0x80;
    }
    Some(base)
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

    pub fn start<const BASE: u32, const PAGE: u32>(
        store: &Bonds<BASE, PAGE>,
        slot: u8,
    ) -> Result<Self, Error> {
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

    pub fn finish(
        self,
        link: Link,
        encryption: &[u8; 17],
        identity: &[u8; 23],
    ) -> Option<(Link, Pending)> {
        if encryption[16] != JUST_WORKS_KEY {
            return None;
        }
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
    pub fn slot(&self) -> u8 {
        self.slot
    }

    pub fn is_new(&self) -> bool {
        !self.refresh
    }

    pub async fn save<const BASE: u32, const PAGE: u32>(
        &mut self,
        store: &mut Bonds<BASE, PAGE>,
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
        if !matches!(encryption[16], JUST_WORKS_KEY | AUTHENTICATED_KEY)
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

    pub fn load<const BASE: u32, const PAGE: u32>(
        store: &'a Bonds<BASE, PAGE>,
    ) -> Result<Self, Error> {
        Self::at(store, store.selected())
    }

    pub fn at<const BASE: u32, const PAGE: u32>(
        store: &'a Bonds<BASE, PAGE>,
        slot: u8,
    ) -> Result<Self, Error> {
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

    fn level(&self) -> u8 {
        if self.encryption[16] == AUTHENTICATED_KEY {
            0x41
        } else {
            LEVEL
        }
    }

    pub fn attributes(&self) -> &[u8] {
        self.attributes
    }

    pub fn refresh<const BASE: u32, const PAGE: u32>(
        store: &Bonds<BASE, PAGE>,
        slot: u8,
    ) -> Result<Pending, Error> {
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
            resolved: connected[8] & 1 != 0,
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
    Rejected(u8),
}

pub struct Reconnect<'a> {
    handle: u16,
    peer: &'a Peer<'a>,
    resolved: bool,
    state: State,
}

impl Reconnect<'_> {
    pub fn receive(&mut self, data: &[u8], reply: impl FnOnce(u16, &[u8; 17]) -> bool) -> Step {
        if event(self.handle, data) && matches!(self.state, State::Waiting | State::Replied) {
            match word(data, 0) {
                Some(0x14) if matches!(self.state, State::Waiting) && data.len() >= 27 => {
                    // S140 DRGN-10340 can report the private address on this same handle.
                    let private = self.resolved && data[8] >> 1 == 2 && data[14] >> 6 == 1;
                    self.state = if !private && !self.peer.matches(&data[8..15]) {
                        State::Rejected(1)
                    } else if data[16..26] != [0; 10] {
                        State::Rejected(2)
                    } else if data[26] & 0b111 != 1 {
                        State::Rejected(3)
                    } else if !reply(self.handle, self.peer.encryption) {
                        State::Rejected(4)
                    } else {
                        self.state = State::Replied;
                        return Step::Waiting;
                    };
                    return Step::Reject;
                }
                Some(super::super::SECURITY)
                    if matches!(self.state, State::Replied)
                        && data.get(8..10) == Some(&[self.peer.level(), 16]) =>
                {
                    self.state = State::Encrypted;
                    return Step::Ready;
                }
                Some(0x12 | 0x21..=0x24 | 0x39 | super::super::MTU_REQUEST) => {
                    return Step::Forward;
                }
                _ => (),
            }
        }
        self.state = State::Rejected(0);
        Step::Reject
    }

    pub fn rejection_detail(&self, event: u8) -> u32 {
        let reason = match self.state {
            State::Rejected(reason) => reason,
            _ => 0,
        };
        u32::from(event) | (u32::from(reason) << 8)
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
        link.paired_level = Some(self.peer.level());
        Some(link)
    }
}
