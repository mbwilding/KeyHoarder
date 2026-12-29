//! Five opaque peer records. The Bluetooth backend owns the data format.
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use settings_store::{Found, Layout};
use zeroize::Zeroizing;

pub const COUNT: usize = 5;
const HEADER: usize = 16;
const FORMAT: [u8; 4] = *b"BLE\x01";
pub const MAX_PEER: usize = 512;
pub const SIZE: usize = HEADER + COUNT * MAX_PEER;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Store(settings_store::Error),
    Format,
    Slot,
    Occupied,
    Length,
}

pub struct Bonds<const BASE: u32, const PAGE: u32> {
    record: Zeroizing<[u8; SIZE]>,
    current: Option<Found>,
    next: u32,
}

impl<const BASE: u32, const PAGE: u32> Bonds<BASE, PAGE> {
    pub const LAYOUT: Layout = Layout {
        base: BASE,
        slot_size: PAGE,
    };
    const SELECT: u32 = BASE + 2 * PAGE;
    pub const END: u32 = BASE + 3 * PAGE;

    pub async fn load(flash: &mut impl ReadNorFlash) -> Result<Self, Error> {
        let mut store = Self::blank();
        store.initialise(flash).await?;
        Ok(store)
    }

    pub async fn initialise(&mut self, flash: &mut impl ReadNorFlash) -> Result<(), Error> {
        self.read(flash).await?;
        if self.current.is_none() {
            let mut block = Zeroizing::new([0; 128]);
            for at in (BASE..Self::END).step_by(block.len()) {
                flash
                    .read(at, &mut *block)
                    .await
                    .map_err(|_| Error::Store(settings_store::Error::Flash))?;
                if *block != [0xff; 128] {
                    return Err(Error::Format);
                }
            }
        }
        Ok(())
    }

    pub fn blank() -> Self {
        const {
            assert!(SIZE as u32 + settings_store::PAYLOAD <= PAGE);
            assert!(PAGE.is_multiple_of(128));
        }

        Self {
            record: Zeroizing::new([0; SIZE]),
            current: None,
            next: Self::SELECT,
        }
    }

    async fn read(&mut self, flash: &mut impl ReadNorFlash) -> Result<(), Error> {
        self.current = settings_store::load(flash, Self::LAYOUT, self.record.as_mut_slice())
            .await
            .map_err(Error::Store)?;
        let Some(found) = self.current else {
            self.record.fill(0);
            self.record[..4].copy_from_slice(&FORMAT);
            return Ok(());
        };
        if found.len != SIZE
            || self.record[..4] != FORMAT
            || usize::from(self.selected()) >= COUNT
            || self.record[5] != 0
            || (0..COUNT).any(|slot| self.len(slot) > MAX_PEER)
        {
            return Err(Error::Format);
        }
        self.read_selection(flash, found.sequence).await
    }

    async fn read_selection(
        &mut self,
        flash: &mut impl ReadNorFlash,
        sequence: u32,
    ) -> Result<(), Error> {
        let mut block = [0; 64];
        for offset in (0..PAGE).step_by(block.len()) {
            flash
                .read(Self::SELECT + offset, &mut block)
                .await
                .map_err(|_| Error::Store(settings_store::Error::Flash))?;
            if offset == 0 && block[..8] != stamp(sequence) {
                return Ok(());
            }
            let skip = if offset == 0 { 2 } else { 0 };
            for (i, &word) in block.as_chunks::<4>().0.iter().enumerate().skip(skip) {
                if word == [0xff; 4] {
                    self.next = Self::SELECT + offset + i as u32 * 4;
                    return Ok(());
                }
                if usize::from(word[0]) < COUNT && word == choice(word[0]) {
                    self.record[4] = word[0];
                }
            }
        }
        self.next = Self::END;
        Ok(())
    }

    pub fn selected(&self) -> u8 {
        self.record[4]
    }

    pub fn occupied(&self) -> [bool; COUNT] {
        core::array::from_fn(|i| self.len(i) != 0)
    }

    pub fn peer(&self) -> Option<&[u8]> {
        self.peer_at(usize::from(self.selected()))
    }

    pub fn peer_at(&self, slot: usize) -> Option<&[u8]> {
        if slot >= COUNT {
            return None;
        }
        let n = self.len(slot);
        let start = HEADER + slot * MAX_PEER;
        (n != 0).then_some(&self.record[start..start + n])
    }

    fn len(&self, slot: usize) -> usize {
        let i = 6 + slot * 2;
        u16::from_le_bytes([self.record[i], self.record[i + 1]]) as usize
    }

    pub async fn select(mut self, flash: &mut impl NorFlash, slot: u8) -> Result<Self, Error> {
        self.choose(flash, slot).await?;
        Ok(self)
    }

    pub async fn choose(&mut self, flash: &mut impl NorFlash, slot: u8) -> Result<(), Error> {
        if usize::from(slot) >= COUNT {
            return Err(Error::Slot);
        }
        if self.selected() == slot {
            return Ok(());
        }
        self.record[4] = slot;
        let Some(current) = self.current.filter(|_| self.next < Self::END) else {
            return self.save(flash).await;
        };
        if self.next == Self::SELECT {
            flash
                .erase(Self::SELECT, Self::END)
                .await
                .map_err(|_| Error::Store(settings_store::Error::Flash))?;
            verified_write(flash, Self::SELECT, &stamp(current.sequence)).await?;
            self.next += 8;
        }
        verified_write(flash, self.next, &choice(slot)).await?;
        self.next += 4;
        Ok(())
    }

    pub async fn pair_new(
        mut self,
        flash: &mut impl NorFlash,
        slot: u8,
        data: &[u8],
    ) -> Result<Self, Error> {
        if self.peer_at(usize::from(slot)).is_some() {
            return Err(Error::Occupied);
        }
        self.commit(flash, slot, data).await?;
        Ok(self)
    }

    pub async fn pair(mut self, flash: &mut impl NorFlash, data: &[u8]) -> Result<Self, Error> {
        self.commit(flash, self.selected(), data).await?;
        Ok(self)
    }

    pub async fn commit(
        &mut self,
        flash: &mut impl NorFlash,
        slot: u8,
        data: &[u8],
    ) -> Result<(), Error> {
        if data.is_empty() || data.len() > MAX_PEER {
            return Err(Error::Length);
        }
        if usize::from(slot) >= COUNT {
            return Err(Error::Slot);
        }
        if self.peer_at(usize::from(slot)) == Some(data) {
            return self.choose(flash, slot).await;
        }
        self.record[4] = slot;
        self.replace(flash, slot, data).await
    }

    pub async fn forget(mut self, flash: &mut impl NorFlash, slot: u8) -> Result<Self, Error> {
        self.clear(flash, slot).await?;
        Ok(self)
    }

    pub async fn clear(&mut self, flash: &mut impl NorFlash, slot: u8) -> Result<(), Error> {
        self.replace(flash, slot, &[]).await
    }

    async fn replace(
        &mut self,
        flash: &mut impl NorFlash,
        slot: u8,
        data: &[u8],
    ) -> Result<(), Error> {
        let slot = usize::from(slot);
        if slot >= COUNT {
            return Err(Error::Slot);
        }
        if self.peer_at(slot).unwrap_or_default() == data {
            return Ok(());
        }
        let retire = self.current.filter(|_| self.peer_at(slot).is_some());
        let at = 6 + 2 * slot;
        self.record[at..at + 2].copy_from_slice(&(data.len() as u16).to_le_bytes());
        let start = HEADER + slot * MAX_PEER;
        self.record[start..start + MAX_PEER].fill(0);
        self.record[start..start + data.len()].copy_from_slice(data);
        if let Err(error) = self.save(flash).await {
            // A retry must not take an unsaved peer for a stored one.
            if retire.is_none() {
                self.record[at..at + 2].fill(0);
            }
            return Err(error);
        }
        if let Some(old) = retire {
            let page = Self::LAYOUT.base + old.slot as u32 * PAGE;
            flash
                .erase(page, page + PAGE)
                .await
                .map_err(|_| Error::Store(settings_store::Error::Flash))?;
        }
        Ok(())
    }

    async fn save(&mut self, flash: &mut impl NorFlash) -> Result<(), Error> {
        self.next = Self::SELECT;
        self.current = Some(
            settings_store::save(flash, Self::LAYOUT, self.current, self.record.as_slice())
                .await
                .map_err(Error::Store)?,
        );
        Ok(())
    }
}

fn stamp(sequence: u32) -> [u8; 8] {
    let mut bytes = [0; 8];
    bytes[..4].copy_from_slice(&sequence.to_le_bytes());
    bytes[4..].copy_from_slice(&(!sequence).to_le_bytes());
    bytes
}

fn choice(slot: u8) -> [u8; 4] {
    [slot, !slot, slot, !slot]
}

async fn verified_write<const N: usize>(
    flash: &mut impl NorFlash,
    at: u32,
    bytes: &[u8; N],
) -> Result<(), Error> {
    let mut check = [0; N];
    flash
        .write(at, bytes)
        .await
        .map_err(|_| Error::Store(settings_store::Error::Flash))?;
    flash
        .read(at, &mut check)
        .await
        .map_err(|_| Error::Store(settings_store::Error::Flash))?;
    if check != *bytes {
        return Err(Error::Store(settings_store::Error::Verify));
    }
    Ok(())
}
