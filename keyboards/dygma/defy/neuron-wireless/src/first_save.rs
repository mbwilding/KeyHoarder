use crate::bootloader::N2;
use dygma_device::diagnostic_wire::SettingsPages;
use embassy_futures::yield_now;
use embassy_nrf::{nvmc::Nvmc, pac};
use embedded_storage::nor_flash::{NorFlash as _, ReadNorFlash as _};
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashErrorKind as Error, ReadNorFlash,
};
use focus_protocol::{
    Focus,
    image::{self, SIZE, SaveState, volume},
};
use sha2::{Digest, Sha256};

const LOADER: u32 = 0x77000;
const START: u32 = LOADER - SIZE as u32;
const PIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/profile.pin"));

struct Pages<'a>(&'a mut Nvmc<'static>);

fn address(offset: u32, len: usize) -> Result<u32, Error> {
    if (offset as usize)
        .checked_add(len)
        .is_none_or(|end| end > SIZE)
    {
        return Err(Error::OutOfBounds);
    }
    Ok(START + offset)
}

fn powered() -> bool {
    let status = pac::POWER.usbregstatus().read();
    status.vbusdetect()
        && status.outputrdy()
        && pac::POWER.events_usbremoved().read() == 0
        && pac::POWER.events_pofwarn().read() == 0
        && pac::USBD.events_usbreset().read() == 0
        && !pac::WDT.runstatus().read().runstatus()
}

impl ErrorType for Pages<'_> {
    type Error = Error;
}

impl ReadNorFlash for Pages<'_> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        SIZE
    }

    async fn read(&mut self, offset: u32, data: &mut [u8]) -> Result<(), Error> {
        let addr = address(offset, data.len())?;
        for (i, bytes) in data.chunks_mut(64).enumerate() {
            yield_now().await;
            self.0
                .read(addr + (64 * i) as u32, bytes)
                .map_err(|_| Error::Other)?;
        }
        Ok(())
    }
}

impl NorFlash for Pages<'_> {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = volume::PAGE;

    async fn erase(&mut self, _: u32, _: u32) -> Result<(), Error> {
        Err(Error::Other)
    }

    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Error> {
        let addr = address(offset, bytes.len())?;
        if bytes.len() != 4 || !offset.is_multiple_of(4) {
            return Err(Error::NotAligned);
        }
        yield_now().await;
        let mut old = [0; 4];
        self.0.read(addr, &mut old).map_err(|_| Error::Other)?;
        if old != [255; 4] || !powered() {
            return Err(Error::Other);
        }
        self.0.write(addr, bytes).map_err(|_| Error::Other)
    }
}

#[inline(never)]
pub fn boot(focus: &mut Focus, loader: &mut Option<N2<Nvmc<'static>>>, snapshot: SettingsPages) {
    let (
        Some(loader),
        SettingsPages::Scanned {
            loader: LOADER,
            blank,
        },
    ) = (loader, snapshot)
    else {
        return;
    };
    if PIN.len() != 32 {
        return;
    }
    if blank == [true; 2] {
        focus.save_state = SaveState::Ready;
        return;
    }
    let mut pages = [0; SIZE];
    if loader.flash().read(START, &mut pages).is_err() {
        focus.save_state = SaveState::Failed;
    } else if volume::fingerprint(&pages) != PIN {
        focus.save_state = SaveState::Occupied;
    } else if image::restore_at_boot(focus, &pages).is_ok() {
        focus.save_state = SaveState::Loaded;
    } else {
        focus.save_state = SaveState::Failed;
    }
}

pub async fn save(focus: &mut Focus, loader: &mut Option<N2<Nvmc<'static>>>) -> SaveState {
    let Some(loader) = loader else {
        return SaveState::Disabled;
    };
    if PIN.len() != 32 || !powered() {
        return SaveState::Failed;
    }
    let mut target = [255; SIZE];
    if image::snapshot(focus, &mut target, yield_now)
        .await
        .is_err()
    {
        return SaveState::Failed;
    }
    let mut hash = Sha256::new();
    for chunk in target.chunks(64) {
        hash.update(chunk);
        yield_now().await;
    }
    if hash.finalize().as_slice() != PIN {
        return SaveState::Mismatch;
    }
    let mut media = Pages(loader.flash());
    match volume::provision(&mut media, &target).await {
        Ok(_) => SaveState::Verified,
        Err(image::writer::Failure::Rejected) => SaveState::Occupied,
        Err(_) => SaveState::Failed,
    }
}
