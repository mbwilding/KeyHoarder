#![no_std]
#![forbid(unsafe_code)]

//! One settings record kept in two alternating slots. A save erases the older slot, writes the
//! payload, then the header, then reads both back. A power cut at any point leaves the previous
//! record loadable, because a slot only counts once its header and payload checksums match.

use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};

const MAGIC: u32 = 0x3153_424b;
const FORMAT: u16 = 1;
const HEADER: usize = 24;
/// Payload offset within a slot. The header area before it stays erased until the commit.
pub const PAYLOAD: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Start of the first slot. The second slot follows it.
    pub base: u32,
    pub slot_size: u32,
}

impl Layout {
    fn slot(self, index: usize) -> u32 {
        self.base + self.slot_size * index as u32
    }

    pub const fn capacity(self) -> usize {
        (self.slot_size - PAYLOAD) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub slot: usize,
    pub sequence: u32,
    pub len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Flash,
    TooLarge,
    Layout,
    Verify,
}

pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(!0, data) ^ !0
}

/// Advance the CRC state. Start with all bits set and complement the final state.
pub fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    crc
}

struct Header {
    sequence: u32,
    len: u32,
    payload_crc: u32,
}

impl Header {
    fn encode(&self) -> [u8; HEADER] {
        let mut out = [0; HEADER];
        out[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        out[4..6].copy_from_slice(&FORMAT.to_le_bytes());
        out[8..12].copy_from_slice(&self.sequence.to_le_bytes());
        out[12..16].copy_from_slice(&self.len.to_le_bytes());
        out[16..20].copy_from_slice(&self.payload_crc.to_le_bytes());
        let crc = crc32(&out[..20]);
        out[20..24].copy_from_slice(&crc.to_le_bytes());
        out
    }

    fn decode(bytes: &[u8; HEADER]) -> Option<Self> {
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        if word(0) != MAGIC
            || u16::from_le_bytes([bytes[4], bytes[5]]) != FORMAT
            || word(20) != crc32(&bytes[..20])
        {
            return None;
        }
        Some(Self {
            sequence: word(8),
            len: word(12),
            payload_crc: word(16),
        })
    }
}

fn check(capacity: usize, layout: Layout, erase: usize) -> Result<(), Error> {
    if layout.slot_size as usize <= PAYLOAD as usize
        || !(layout.slot_size as usize).is_multiple_of(erase)
        || !(layout.base as usize).is_multiple_of(erase)
        || (layout.base as usize + 2 * layout.slot_size as usize) > capacity
    {
        return Err(Error::Layout);
    }
    Ok(())
}

async fn header<F: ReadNorFlash>(
    flash: &mut F,
    layout: Layout,
    slot: usize,
) -> Result<Option<Header>, Error> {
    let mut bytes = [0; HEADER];
    flash
        .read(layout.slot(slot), &mut bytes)
        .await
        .map_err(|_| Error::Flash)?;
    Ok(Header::decode(&bytes))
}

/// Produces the part of a payload that starts at an offset.
type Fill<'a> = dyn FnMut(usize, &mut [u8]) + 'a;

async fn payload_crc<F: ReadNorFlash>(
    flash: &mut F,
    start: u32,
    len: usize,
    mut compare: Option<&mut Fill<'_>>,
) -> Result<Option<u32>, Error> {
    let mut chunk = [0u8; 64];
    let mut crc = !0;
    let mut done = 0;
    while done < len {
        let n = (len - done).min(chunk.len());
        let part = &mut chunk[..n];
        flash
            .read(start + done as u32, part)
            .await
            .map_err(|_| Error::Flash)?;
        if let Some(fill) = compare.as_mut() {
            let mut expected = [0u8; 64];
            fill(done, &mut expected[..n]);
            if expected[..n] != *part {
                return Ok(None);
            }
        }
        crc = crc32_update(crc, part);
        done += n;
    }
    Ok(Some(crc ^ !0))
}

/// Finds the newest valid record and copies its payload into `out`.
pub async fn load<F: ReadNorFlash>(
    flash: &mut F,
    layout: Layout,
    out: &mut [u8],
) -> Result<Option<Found>, Error> {
    newest(flash, layout, Some(out)).await
}

/// Finds the newest valid record without copying it, for flash that can be read in place.
pub async fn find<F: ReadNorFlash>(flash: &mut F, layout: Layout) -> Result<Option<Found>, Error> {
    newest(flash, layout, None).await
}

async fn newest<F: ReadNorFlash>(
    flash: &mut F,
    layout: Layout,
    mut out: Option<&mut [u8]>,
) -> Result<Option<Found>, Error> {
    check(flash.capacity(), layout, 1)?;
    let mut candidates = [None, None];
    for (slot, candidate) in candidates.iter_mut().enumerate() {
        *candidate = header(flash, layout, slot)
            .await?
            .filter(|h| h.len as usize <= layout.capacity())
            .map(|h| (slot, h));
    }
    if let [Some((_, a)), Some((_, b))] = &candidates
        && b.sequence.wrapping_sub(a.sequence) as i32 > 0
    {
        candidates.swap(0, 1);
    }
    for (slot, h) in candidates.into_iter().flatten() {
        let len = h.len as usize;
        let start = layout.slot(slot) + PAYLOAD;
        if payload_crc(flash, start, len, None).await? != Some(h.payload_crc) {
            continue;
        }
        if let Some(out) = out.as_mut() {
            let dst = out.get_mut(..len).ok_or(Error::TooLarge)?;
            flash.read(start, dst).await.map_err(|_| Error::Flash)?;
            if crc32(dst) != h.payload_crc {
                continue;
            }
        }
        return Ok(Some(Found {
            slot,
            sequence: h.sequence,
            len,
        }));
    }
    Ok(None)
}

/// Writes `payload` into the slot `current` does not occupy and verifies it.
pub async fn save<F: NorFlash>(
    flash: &mut F,
    layout: Layout,
    current: Option<Found>,
    payload: &[u8],
) -> Result<Found, Error> {
    save_with(flash, layout, current, payload.len(), |at, out| {
        out.copy_from_slice(&payload[at..at + out.len()])
    })
    .await
}

/// Writes a payload of `len` bytes that `fill` produces in parts. `fill` is asked for every
/// part again to verify, so it must keep giving the same bytes.
pub async fn save_with<F: NorFlash>(
    flash: &mut F,
    layout: Layout,
    current: Option<Found>,
    len: usize,
    mut fill: impl FnMut(usize, &mut [u8]),
) -> Result<Found, Error> {
    check(flash.capacity(), layout, F::ERASE_SIZE)?;
    if !HEADER.is_multiple_of(F::WRITE_SIZE)
        || !(PAYLOAD as usize).is_multiple_of(F::WRITE_SIZE)
        || !F::ERASE_SIZE.is_multiple_of(F::WRITE_SIZE)
    {
        return Err(Error::Layout);
    }
    if len > layout.capacity() || !len.is_multiple_of(4) {
        return Err(Error::TooLarge);
    }
    let slot = current.map_or(0, |c| 1 - c.slot);
    let sequence = current.map_or(1, |c| c.sequence.wrapping_add(1));
    let start = layout.slot(slot);
    flash
        .erase(start, start + layout.slot_size)
        .await
        .map_err(|_| Error::Flash)?;
    let mut chunk = [0u8; 256];
    let mut crc = !0;
    let mut done = 0;
    while done < len {
        let n = (len - done).min(chunk.len());
        fill(done, &mut chunk[..n]);
        crc = crc32_update(crc, &chunk[..n]);
        // Pad only the physical write. The header and CRC cover the original record.
        let written = n.next_multiple_of(F::WRITE_SIZE);
        chunk[n..written].fill(0xff);
        flash
            .write(start + PAYLOAD + done as u32, &chunk[..written])
            .await
            .map_err(|_| Error::Flash)?;
        done += n;
    }
    let header = Header {
        sequence,
        len: len as u32,
        payload_crc: crc ^ !0,
    };
    let bytes = header.encode();
    flash.write(start, &bytes).await.map_err(|_| Error::Flash)?;
    let mut back = [0; HEADER];
    flash
        .read(start, &mut back)
        .await
        .map_err(|_| Error::Flash)?;
    if back != bytes
        || payload_crc(flash, start + PAYLOAD, len, Some(&mut fill)).await?
            != Some(header.payload_crc)
    {
        return Err(Error::Verify);
    }
    Ok(Found {
        slot,
        sequence,
        len,
    })
}

#[cfg(test)]
mod tests;
