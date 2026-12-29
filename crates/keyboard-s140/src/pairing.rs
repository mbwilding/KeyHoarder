//! S140 Secure Connections with physical passkey entry.
pub mod bonded;
use super::{Link, word};
use p256::{PublicKey, SecretKey, ecdh::diffie_hellman, elliptic_curve::sec1::ToEncodedPoint};
use zeroize::Zeroizing;

pub const PARAMETERS: [u8; 5] = [0x26, 16, 16, 0, 0];
pub const LEVEL: u8 = 0x41;

pub struct Exchange(SecretKey);

impl Exchange {
    pub fn new(random: &[u8; 32]) -> Option<Self> {
        SecretKey::from_slice(random).ok().map(Self)
    }

    pub fn public(&self) -> [u8; 64] {
        let encoded = self.0.public_key().to_encoded_point(false);
        let mut bytes = [0; 64];
        bytes.copy_from_slice(&encoded.as_bytes()[1..]);
        for axis in bytes.as_chunks_mut::<32>().0 {
            axis.reverse();
        }
        bytes
    }

    pub fn finish(self, peer: &[u8; 64]) -> Option<Zeroizing<[u8; 32]>> {
        let mut point = [4; 65];
        point[1..].copy_from_slice(peer);
        for axis in point[1..].as_chunks_mut::<32>().0 {
            axis.reverse();
        }
        let public = PublicKey::from_sec1_bytes(&point).ok()?;
        let shared = diffie_hellman(self.0.to_nonzero_scalar(), public.as_affine());
        let mut key = Zeroizing::new([0; 32]);
        key.copy_from_slice(shared.raw_secret_bytes());
        key.reverse();
        Some(key)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Step {
    Parameters,
    RequestDigits,
    Exchange(u32),
    Forward,
    Waiting,
    Ready,
    Reject,
}

#[derive(Default)]
pub struct Pairing {
    handle: Option<u16>,
    fixed_address: Option<[u8; 7]>,
    accepted: bool,
    requested: bool,
    answered: bool,
    exchanged: bool,
    authenticated: bool,
    encrypted: bool,
    rejected: bool,
}

impl Pairing {
    pub fn submitted(&mut self) -> bool {
        if !self.requested || self.answered || self.rejected {
            return false;
        }
        self.answered = true;
        true
    }

    pub fn receive(&mut self, link: &Link, data: &[u8]) -> Step {
        self.advance(link, data, false)
    }

    fn advance(&mut self, link: &Link, data: &[u8], bond: bool) -> Step {
        let step = self.decode(link, data, bond).unwrap_or(Step::Reject);
        self.rejected |= step == Step::Reject;
        step
    }

    fn decode(&mut self, link: &Link, data: &[u8], bond: bool) -> Option<Step> {
        if self.rejected
            || link.closed
            || link.encrypted
            || self.handle.is_some_and(|h| h != link.handle)
            || usize::from(word(data, 2)?) != data.len()
            || word(data, 4)? != link.handle
        {
            return None;
        }
        match word(data, 0)? {
            0x13 if !self.accepted => {
                let &[flags, min, max, own, _] = data.get(8..)?.first_chunk()?;
                if flags & 0x84 != 4
                    || bond && (flags & 1 == 0 || own & 2 == 0 && self.fixed_address.is_none())
                    || !matches!(flags >> 4, 0 | 1 | 4)
                    || !matches!(min, 0 | 7..=16)
                    || max != 16
                {
                    return None;
                }
                if own & 2 != 0 {
                    self.fixed_address = None;
                }
                self.accepted = true;
                self.handle = Some(link.handle);
                return Some(Step::Parameters);
            }
            0x17 if self.accepted && !self.requested && *data.get(8)? == 1 => {
                self.requested = true;
                return Some(Step::RequestDigits);
            }
            0x18 if self.accepted && !self.exchanged && *data.get(12)? & 1 == 0 => {
                self.exchanged = true;
                return Some(Step::Exchange(u32::from_le_bytes(
                    *data.get(8..)?.first_chunk()?,
                )));
            }
            0x19 if self.exchanged && self.answered && !self.authenticated => {
                let &[status, flags, levels, _, own, peer] = data.get(8..)?.first_chunk()?;
                if status != 0
                    || flags & 12 != (8 | u8::from(bond) << 2)
                    || levels & 8 == 0
                    || bond
                        && (own != 1 || peer != if self.fixed_address.is_some() { 0 } else { 2 })
                {
                    return None;
                }
                self.authenticated = true;
            }
            super::SECURITY if self.exchanged && self.answered && !self.encrypted => {
                if data.get(8..10)? != [LEVEL, 16] {
                    return None;
                }
                self.encrypted = true;
            }
            0x10
            | 0x11
            | 0x13..=0x19
            | super::SECURITY
            | 0x1b
            | super::CLIENT_TIMEOUT
            | super::SERVER_TIMEOUT
            | super::WRITE => return None,
            _ => return Some(Step::Forward),
        }
        Some(if self.authenticated && self.encrypted {
            Step::Ready
        } else {
            Step::Waiting
        })
    }

    pub fn authorise(self, mut link: Link) -> Option<Link> {
        if self.rejected
            || !self.authenticated
            || !self.encrypted
            || link.closed
            || self.handle != Some(link.handle)
        {
            return None;
        }
        link.encrypted = true;
        link.secure_only = true;
        Some(link)
    }
}

#[test]
fn nordic_public_keys_and_shared_secrets_are_little_endian() {
    let alice = Exchange::new(&[1; 32]).unwrap();
    let bob = Exchange::new(&[2; 32]).unwrap();
    let a = alice.public();
    let b = bob.public();
    let mut expected = *diffie_hellman(alice.0.to_nonzero_scalar(), bob.0.public_key().as_affine())
        .raw_secret_bytes();
    expected.reverse();
    assert_eq!(&*alice.finish(&b).unwrap(), &expected[..]);
    assert_eq!(&*bob.finish(&a).unwrap(), &expected[..]);
    assert!(Exchange::new(&[1; 32]).unwrap().finish(&[0; 64]).is_none());
    assert!(Exchange::new(&[0; 32]).is_none());
}
