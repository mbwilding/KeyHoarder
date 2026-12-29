use crate::{Rows, battery::Battery};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, aead::AeadInPlace};

const POLL_DOMAIN: &[u8] = b"Corne";

pub type Poll = [u8; 40];
pub type Reply = [u8; 46];

pub struct Link {
    cipher: XChaCha20Poly1305,
    boot: [u8; 16],
    sequence: u64,
}

impl Link {
    pub fn new(key: &[u8; 32], boot: [u8; 16]) -> Self {
        Self {
            cipher: XChaCha20Poly1305::new(key.into()),
            boot,
            sequence: 0,
        }
    }

    fn nonce(&mut self) -> [u8; 24] {
        let mut nonce = [0; 24];
        nonce[..16].copy_from_slice(&self.boot);
        nonce[16..].copy_from_slice(&self.sequence.to_le_bytes());
        self.sequence = self.sequence.checked_add(1).unwrap();
        nonce
    }

    pub fn poll(&mut self) -> Poll {
        let nonce = self.nonce();
        let mut poll = [0; 40];
        poll[..24].copy_from_slice(&nonce);
        let tag = self
            .cipher
            .encrypt_in_place_detached(&nonce.into(), POLL_DOMAIN, &mut [])
            .unwrap();
        poll[24..].copy_from_slice(&tag);
        poll
    }

    pub fn reply(&mut self, poll: &Poll, rows: Rows, battery: Battery) -> Option<Reply> {
        self.cipher
            .decrypt_in_place_detached(
                (&poll[..24]).into(),
                POLL_DOMAIN,
                &mut [],
                (&poll[24..]).into(),
            )
            .ok()?;
        let nonce = self.nonce();
        let mut reply = [0; 46];
        reply[24..28].copy_from_slice(&rows);
        reply[28..30].copy_from_slice(&battery.encode());
        let tag = self
            .cipher
            .encrypt_in_place_detached(&nonce.into(), poll, &mut reply[24..30])
            .ok()?;
        reply[..24].copy_from_slice(&nonce);
        reply[30..].copy_from_slice(&tag);
        Some(reply)
    }

    pub fn read(&self, poll: &Poll, reply: &Reply) -> Option<(Rows, Battery)> {
        let mut rows: [u8; 6] = reply[24..30].try_into().ok()?;
        self.cipher
            .decrypt_in_place_detached(
                (&reply[..24]).into(),
                poll,
                &mut rows,
                (&reply[30..]).into(),
            )
            .ok()?;
        Some((
            rows[..4].try_into().ok()?,
            Battery::decode([rows[4], rows[5]]),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_poll_and_paired_half_can_supply_keys() {
        let mut left = Link::new(&[7; 32], [1; 16]);
        let mut right = Link::new(&[7; 32], [2; 16]);
        let mut other = Link::new(&[8; 32], [3; 16]);
        let poll = left.poll();
        let rows = [3, 2, 1, 4];
        let cell = Battery {
            mv: 3890,
            usb: false,
        };
        assert!(other.reply(&poll, rows, cell).is_none());
        let mut reply = right.reply(&poll, rows, cell).unwrap();
        assert_eq!(left.read(&poll, &reply), Some((rows, cell)));
        let next = left.poll();
        assert!(left.read(&next, &reply).is_none());
        reply[28] ^= 4;
        assert!(left.read(&poll, &reply).is_none());
    }
}
