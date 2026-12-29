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

    fn seal(&mut self, domain: &[u8], frame: &mut [u8]) {
        let nonce = self.nonce();
        let (header, rest) = frame.split_at_mut(24);
        let (payload, tag) = rest.split_at_mut(rest.len() - 16);
        header.copy_from_slice(&nonce);
        tag.copy_from_slice(
            &self
                .cipher
                .encrypt_in_place_detached(&nonce.into(), domain, payload)
                .unwrap(),
        );
    }

    fn open(&self, domain: &[u8], frame: &[u8], payload: &mut [u8]) -> Option<()> {
        if frame.len() != 40 + payload.len() {
            return None;
        }
        let (header, rest) = frame.split_at(24);
        let (body, tag) = rest.split_at(payload.len());
        payload.copy_from_slice(body);
        self.cipher
            .decrypt_in_place_detached(header.into(), domain, payload, tag.into())
            .ok()
    }

    pub fn poll(&mut self) -> Poll {
        let mut poll = [0; 40];
        self.seal(POLL_DOMAIN, &mut poll);
        poll
    }

    pub fn reply(&mut self, poll: &Poll, rows: Rows, battery: Battery) -> Option<Reply> {
        self.open(POLL_DOMAIN, poll, &mut [])?;
        let mut reply = [0; 46];
        reply[24..28].copy_from_slice(&rows);
        reply[28..30].copy_from_slice(&battery.encode());
        self.seal(poll, &mut reply);
        Some(reply)
    }

    pub fn read(&self, poll: &Poll, reply: &Reply) -> Option<(Rows, Battery)> {
        let mut rows = [0; 6];
        self.open(poll, reply, &mut rows)?;
        Some((
            rows[..4].try_into().ok()?,
            Battery::decode([rows[4], rows[5]]),
        ))
    }

    pub fn screen_request(&mut self, data: &[u8], out: &mut [u8]) {
        assert_eq!(out.len(), 40 + data.len());
        out[24..24 + data.len()].copy_from_slice(data);
        self.seal(b"Corne screen v1", out);
    }

    pub fn read_screen_request(&self, packet: &[u8], data: &mut [u8]) -> Option<()> {
        self.open(b"Corne screen v1", packet, data)
    }

    pub fn screen_reply(&mut self, request: &[u8], data: &[u8; 15]) -> [u8; 55] {
        let mut out = [0; 55];
        out[24..39].copy_from_slice(data);
        self.seal(request, &mut out);
        out
    }

    pub fn read_screen_reply(&self, request: &[u8], reply: &[u8]) -> Option<[u8; 15]> {
        let mut data = [0; 15];
        self.open(request, reply, &mut data)?;
        Some(data)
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
