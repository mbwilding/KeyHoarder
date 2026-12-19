//! Settings persistence in the versioned record format. The record lives in two slots at
//! `0x6F000..0x75000`, below the untouched stock pages, and is only used with the loader at
//! `0x77000`. A first boot migrates the stock pages in memory; nothing is written until a save.

use super::powered;
use crate::n2::N2;
use dygma_device::diagnostic_wire::SettingsPages;
use embassy_futures::{block_on, yield_now};
use embassy_nrf::{
    nvmc::Nvmc,
    pac::{self, nvmc::vals::Wen},
};
use embedded_storage::nor_flash::{NorFlash as _, ReadNorFlash as _};
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashErrorKind as Error, ReadNorFlash,
};
use focus_protocol::{
    Focus, MAX_RECORD, Model,
    image::{self, SIZE, SaveState},
};
use settings_store::{Found, Layout};

const LOADER: u32 = 0x77000;
const STOCK: u32 = LOADER - SIZE as u32;
const PAGE: u32 = 4096;
pub(crate) const LAYOUT: Layout = Layout {
    base: STOCK - 6 * PAGE,
    slot_size: 3 * PAGE,
};
const END: u32 = LAYOUT.base + 2 * LAYOUT.slot_size;
/// Partial erase slices, in milliseconds, and how many add up to a full page erase.
const SLICE_MS: u8 = 10;
const SLICES: usize = 10;
const RECORD: usize = (MAX_RECORD + 3) & !3;

struct Region<'a>(&'a mut Nvmc<'static>);

fn bounds(offset: u32, len: usize) -> Result<(), Error> {
    let end = (offset as usize)
        .checked_add(len)
        .ok_or(Error::OutOfBounds)?;
    if offset < LAYOUT.base || end > END as usize {
        return Err(Error::OutOfBounds);
    }
    Ok(())
}

impl ErrorType for Region<'_> {
    type Error = Error;
}

impl ReadNorFlash for Region<'_> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        512 * 1024
    }

    async fn read(&mut self, offset: u32, data: &mut [u8]) -> Result<(), Error> {
        bounds(offset, data.len())?;
        for (i, bytes) in data.chunks_mut(64).enumerate() {
            yield_now().await;
            self.0
                .read(offset + (64 * i) as u32, bytes)
                .map_err(|_| Error::Other)?;
        }
        Ok(())
    }
}

fn ready() {
    while !pac::NVMC.ready().read().ready() {}
}

impl NorFlash for Region<'_> {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE as usize;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        bounds(from, (to - from) as usize)?;
        if !from.is_multiple_of(PAGE) || !to.is_multiple_of(PAGE) {
            return Err(Error::NotAligned);
        }
        for page in (from..to).step_by(PAGE as usize) {
            for _ in 0..SLICES {
                if !powered() {
                    return Err(Error::Other);
                }
                pac::NVMC.config().write(|w| w.set_wen(Wen::Een));
                pac::NVMC
                    .erasepagepartialcfg()
                    .write(|w| w.set_duration(SLICE_MS));
                pac::NVMC.erasepagepartial().write_value(page);
                ready();
                pac::NVMC.config().write(|w| w.set_wen(Wen::Ren));
                yield_now().await;
            }
            let mut probe = [0; 64];
            for at in (page..page + PAGE).step_by(probe.len()) {
                self.0.read(at, &mut probe).map_err(|_| Error::Other)?;
                if probe != [0xff; 64] {
                    return Err(Error::Other);
                }
            }
        }
        Ok(())
    }

    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Error> {
        bounds(offset, bytes.len())?;
        if !offset.is_multiple_of(4) || !bytes.len().is_multiple_of(4) {
            return Err(Error::NotAligned);
        }
        for (i, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
            if i % 16 == 0 {
                yield_now().await;
            }
            let at = offset + 4 * i as u32;
            let mut old = [0; 4];
            self.0.read(at, &mut old).map_err(|_| Error::Other)?;
            if old != [0xff; 4] || !powered() {
                return Err(Error::Other);
            }
            self.0.write(at, word).map_err(|_| Error::Other)?;
        }
        Ok(())
    }
}

/// Loads the newest record, or migrates the stock pages into memory without writing.
#[inline(never)]
pub fn boot(
    focus: &mut Focus,
    loader: &mut Option<N2<Nvmc<'static>>>,
    pages: SettingsPages,
    current: &mut Option<Found>,
) {
    let (
        Some(loader),
        SettingsPages::Scanned {
            loader: LOADER,
            blank,
        },
    ) = (loader, pages)
    else {
        return;
    };
    let mut record = [0u8; RECORD];
    let mut region = Region(loader.flash());
    match block_on(settings_store::load(&mut region, LAYOUT, &mut record)) {
        Ok(Some(found)) => match Model::decode_record(&record[..found.len]) {
            Ok(model) => {
                *focus.model_mut() = model;
                *current = Some(found);
                focus.save_state = SaveState::Loaded;
                return;
            }
            Err(_) => {
                *current = Some(found);
                focus.save_state = SaveState::Failed;
                return;
            }
        },
        Ok(None) => {}
        Err(_) => {
            focus.save_state = SaveState::Failed;
            return;
        }
    }
    if blank != [true; 2] {
        let mut stock = [0; SIZE];
        if loader.flash().read(STOCK, &mut stock).is_err()
            || image::restore_at_boot(focus, &stock).is_err()
        {
            focus.save_state = SaveState::Failed;
            return;
        }
    }
    // The stock restore rebuilds `Focus`, so set the state afterwards.
    focus.save_state = SaveState::Ready;
}

pub async fn save(
    focus: &mut Focus,
    loader: &mut Option<N2<Nvmc<'static>>>,
    current: &mut Option<Found>,
) -> SaveState {
    let Some(loader) = loader else {
        return SaveState::Disabled;
    };
    if !powered() {
        return SaveState::Failed;
    }
    let mut record = [0u8; RECORD];
    let Ok(len) = focus.model().encode_record(&mut record) else {
        return SaveState::Failed;
    };
    let mut region = Region(loader.flash());
    match settings_store::save(&mut region, LAYOUT, *current, &record[..len]).await {
        Ok(found) => {
            *current = Some(found);
            SaveState::Verified
        }
        Err(_) => SaveState::Failed,
    }
}
