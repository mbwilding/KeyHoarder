//! Settings persistence in the versioned record format. The record lives in two slots at
//! `0x6F000..0x75000`, below the untouched stock pages, and is only used with the loader at
//! `0x77000`. Without a record the defaults apply until the first save.

use super::{power_check, powered};
use crate::n2::N2;
use crate::save_timing::{SERVICE_MS, WRITE_WORDS, page_erase};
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
use keyboard_settings::{Configuration, MAX_RECORD, SaveState};
use settings_store::{Found, Layout};

use dygma_device::defy::memory::{LOADER, PAGE, SETTINGS_START, SLOT_SIZE};
pub(crate) const LAYOUT: Layout = Layout {
    base: SETTINGS_START,
    slot_size: SLOT_SIZE,
};
const _: () = assert!(MAX_RECORD <= LAYOUT.capacity());

pub struct Region<'a, 'd, const PEERS: bool>(&'a mut Nvmc<'d>);

fn bounds<const PEERS: bool>(offset: u32, len: usize) -> Result<(), Error> {
    if !super::contains::<PEERS>(offset, len) {
        return Err(Error::OutOfBounds);
    }
    Ok(())
}

impl<const PEERS: bool> ErrorType for Region<'_, '_, PEERS> {
    type Error = Error;
}

impl<const PEERS: bool> ReadNorFlash for Region<'_, '_, PEERS> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        512 * 1024
    }

    async fn read(&mut self, offset: u32, data: &mut [u8]) -> Result<(), Error> {
        bounds::<PEERS>(offset, data.len())?;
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

async fn service_links<const PEERS: bool>() {
    if PEERS {
        yield_now().await;
    } else {
        // A single yield can start the next stall before either scanner retries.
        embassy_time::Timer::after_millis(SERVICE_MS.into()).await;
    }
}

impl<const PEERS: bool> NorFlash for Region<'_, '_, PEERS> {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE as usize;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        bounds::<PEERS>(
            from,
            to.checked_sub(from).ok_or(Error::OutOfBounds)? as usize,
        )?;
        if !from.is_multiple_of(PAGE) || !to.is_multiple_of(PAGE) {
            return Err(Error::NotAligned);
        }
        let (slice_ms, slices) = page_erase::<PEERS>();
        for page in (from..to).step_by(PAGE as usize) {
            for _ in 0..slices {
                if power_check::<PEERS>().is_err() {
                    return Err(Error::Other);
                }
                pac::NVMC.config().write(|w| w.set_wen(Wen::Een));
                pac::NVMC
                    .erasepagepartialcfg()
                    .write(|w| w.set_duration(slice_ms));
                pac::NVMC.erasepagepartial().write_value(page);
                ready();
                pac::NVMC.config().write(|w| w.set_wen(Wen::Ren));
                service_links::<PEERS>().await;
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
        bounds::<PEERS>(offset, bytes.len())?;
        if !offset.is_multiple_of(4) || !bytes.len().is_multiple_of(4) {
            return Err(Error::NotAligned);
        }
        for (i, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
            if i % WRITE_WORDS == 0 {
                service_links::<PEERS>().await;
            }
            let at = offset + 4 * i as u32;
            let mut old = [0; 4];
            self.0.read(at, &mut old).map_err(|_| Error::Other)?;
            if old != [0xff; 4] || power_check::<PEERS>().is_err() {
                return Err(Error::Other);
            }
            self.0.write(at, word).map_err(|_| Error::Other)?;
        }
        Ok(())
    }
}

/// Loads the newest record.
#[inline(never)]
pub fn boot(
    config: &mut Configuration,
    loader: &mut Option<N2<Nvmc<'_>>>,
    pages: SettingsPages,
    current: &mut Option<Found>,
) {
    let (Some(loader), SettingsPages::Scanned { loader: LOADER, .. }) = (loader, pages) else {
        return;
    };
    load(config, loader.flash(), current);
}

pub(crate) fn load(config: &mut Configuration, flash: &mut Nvmc<'_>, current: &mut Option<Found>) {
    #[cfg(not(feature = "dock-runtime"))]
    let mut record = [0u8; LAYOUT.capacity()];
    #[cfg(feature = "dock-runtime")]
    let mut record = [0u8; MAX_RECORD];
    let mut region = Region::<false>(flash);
    config.save_state = match block_on(settings_store::load(&mut region, LAYOUT, &mut record)) {
        Ok(Some(found)) => {
            *current = Some(found);
            match config.model_mut().load_record(&record[..found.len]) {
                Ok(()) => SaveState::Loaded,
                Err(_) => SaveState::Failed,
            }
        }
        Ok(None) => SaveState::Ready,
        Err(_) => SaveState::Failed,
    };
}

pub async fn save(
    config: &mut Configuration,
    loader: &mut Option<N2<Nvmc<'_>>>,
    current: &mut Option<Found>,
) -> SaveState {
    let Some(loader) = loader else {
        return SaveState::Disabled;
    };
    if !powered() {
        return SaveState::Failed;
    }
    let mut record = [0u8; MAX_RECORD];
    let Ok(len) = config.model().encode_record(&mut record) else {
        return SaveState::Failed;
    };
    let mut region = Region::<false>(loader.flash());
    match settings_store::save(&mut region, LAYOUT, *current, &record[..len]).await {
        Ok(found) => {
            *current = Some(found);
            SaveState::Saved
        }
        Err(_) => SaveState::Failed,
    }
}

#[cfg(feature = "radio-trial")]
pub struct BondFlash<'d>(N2<Nvmc<'d>>);

#[cfg(feature = "radio-trial")]
impl<'d> BondFlash<'d> {
    pub fn open(flash: Nvmc<'d>) -> Result<Self, u32> {
        power_check::<true>()?;
        Self::probe(flash)
    }

    pub async fn load_into(
        flash: Nvmc<'d>,
        store: &mut crate::ble_host::bonds::Bonds,
        docked: bool,
    ) -> Result<Result<(), crate::ble_host::bonds::Error>, u32> {
        let mut flash = if docked {
            Self::probe(flash)?
        } else {
            Self::open(flash)?
        };
        Ok(store.initialise(&mut flash.pages()).await)
    }

    fn probe(flash: Nvmc<'d>) -> Result<Self, u32> {
        let uicr = core::array::from_fn(|i| pac::UICR.nrffw(i).read());
        N2::probe(flash, uicr)
            .map(Self)
            .ok_or(dygma_device::defy::trial::storage::LOADER)
    }

    pub fn pages(&mut self) -> Region<'_, 'd, true> {
        Region::<true>(self.0.flash())
    }
}
