//! Settings persistence in the versioned record format, in two slots at the top of the first
//! 128 KiB of flash. The flash is memory mapped, so a record loads without being copied, and a
//! save writes it in parts: the board has no room for a whole record beside the settings.

use embassy_futures::{block_on, yield_now};
use embedded_storage::nor_flash as blocking;
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashErrorKind as Error, ReadNorFlash,
};
use keyboard_settings::{Configuration, MAX_RECORD, SaveState};
use settings_store::{Found, Layout, PAYLOAD};

pub use keyboards::zsa_stm32f303::PAGE;
use keyboards::zsa_stm32f303::{FLASH, SETTINGS};
/// Offsets from the start of flash at `0x08000000`.
pub const LAYOUT: Layout = Layout {
    base: SETTINGS - FLASH,
    slot_size: 4 * PAGE,
};
pub const END: u32 = LAYOUT.base + 2 * LAYOUT.slot_size;

const _: () = assert!(MAX_RECORD + 3 + PAYLOAD as usize <= LAYOUT.slot_size as usize);

/// The settings slots and nothing else of the flash.
struct Region<F>(F);

fn bounds(from: u32, len: usize) -> Result<(), Error> {
    let end = (from as usize).checked_add(len).ok_or(Error::OutOfBounds)?;
    if from < LAYOUT.base || end > END as usize {
        return Err(Error::OutOfBounds);
    }
    Ok(())
}

impl<F> ErrorType for Region<F> {
    type Error = Error;
}

impl<F: blocking::ReadNorFlash> ReadNorFlash for Region<F> {
    const READ_SIZE: usize = 1;

    fn capacity(&self) -> usize {
        END as usize
    }

    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Error> {
        bounds(offset, bytes.len())?;
        yield_now().await;
        self.0.read(offset, bytes).map_err(|_| Error::Other)
    }
}

impl<F: blocking::NorFlash> NorFlash for Region<F> {
    const WRITE_SIZE: usize = F::WRITE_SIZE;
    const ERASE_SIZE: usize = PAGE as usize;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        bounds(
            from,
            to.checked_sub(from).ok_or(Error::OutOfBounds)? as usize,
        )?;
        // The core stalls for each page, so let the scan and USB run between them.
        for page in (from..to).step_by(PAGE as usize) {
            yield_now().await;
            self.0.erase(page, page + PAGE).map_err(|_| Error::Other)?;
        }
        Ok(())
    }

    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Error> {
        bounds(offset, bytes.len())?;
        for (i, part) in bytes.chunks(32).enumerate() {
            yield_now().await;
            self.0
                .write(offset + 32 * i as u32, part)
                .map_err(|_| Error::Other)?;
        }
        Ok(())
    }
}

pub struct Store<F> {
    region: Region<F>,
    current: Option<Found>,
}

impl<F: blocking::NorFlash> Store<F> {
    pub fn new(flash: F) -> Self {
        Self {
            region: Region(flash),
            current: None,
        }
    }

    /// Loads the newest record over the factory settings. `slots` is the mapped flash from
    /// `LAYOUT.base` to `END`.
    pub fn boot(&mut self, config: &mut Configuration, slots: &[u8]) {
        config.save_state = match block_on(settings_store::find(&mut self.region, LAYOUT)) {
            Ok(Some(found)) => {
                self.current = Some(found);
                let at = found.slot * LAYOUT.slot_size as usize + PAYLOAD as usize;
                match slots
                    .get(at..at + found.len)
                    .map(|record| config.model_mut().load_record(record))
                {
                    Some(Ok(())) => SaveState::Loaded,
                    _ => SaveState::Failed,
                }
            }
            Ok(None) => SaveState::Ready,
            Err(_) => SaveState::Failed,
        };
    }

    pub async fn save(&mut self, config: &Configuration) -> SaveState {
        let model = config.model();
        let len = model.encode_part(0, &mut []);
        match settings_store::save_with(&mut self.region, LAYOUT, self.current, len, |at, out| {
            model.encode_part(at, out);
        })
        .await
        {
            Ok(found) => {
                self.current = Some(found);
                SaveState::Saved
            }
            Err(_) => SaveState::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blocking::{NorFlashError, NorFlashErrorKind};
    use std::{boxed::Box, vec, vec::Vec};

    #[derive(Debug)]
    struct Cut;

    impl NorFlashError for Cut {
        fn kind(&self) -> NorFlashErrorKind {
            NorFlashErrorKind::Other
        }
    }

    /// Embassy accepts eight byte writes and programs one half word at a time.
    struct Chip {
        bytes: Vec<u8>,
        budget: usize,
    }

    impl Chip {
        fn spend(&mut self) -> Result<(), Cut> {
            self.budget = self.budget.checked_sub(1).ok_or(Cut)?;
            Ok(())
        }
    }

    impl blocking::ErrorType for &mut Chip {
        type Error = Cut;
    }

    impl blocking::ReadNorFlash for &mut Chip {
        const READ_SIZE: usize = 1;

        fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Cut> {
            let at = offset as usize;
            bytes.copy_from_slice(&self.bytes[at..at + bytes.len()]);
            Ok(())
        }

        fn capacity(&self) -> usize {
            self.bytes.len()
        }
    }

    impl blocking::NorFlash for &mut Chip {
        const WRITE_SIZE: usize = 8;
        const ERASE_SIZE: usize = PAGE as usize;

        fn erase(&mut self, from: u32, to: u32) -> Result<(), Cut> {
            assert!(from.is_multiple_of(PAGE) && to == from + PAGE);
            self.spend()?;
            self.bytes[from as usize..to as usize].fill(0xff);
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Cut> {
            assert!((offset as usize).is_multiple_of(Self::WRITE_SIZE));
            assert!(bytes.len().is_multiple_of(Self::WRITE_SIZE));
            for (i, half) in bytes.chunks(2).enumerate() {
                self.spend()?;
                let at = offset as usize + 2 * i;
                assert_eq!(self.bytes[at..at + 2], [0xff; 2], "programmed twice");
                self.bytes[at..at + 2].copy_from_slice(half);
            }
            Ok(())
        }
    }

    fn chip() -> Chip {
        Chip {
            bytes: vec![0xa5; 256 * 1024],
            budget: usize::MAX,
        }
    }

    fn boot(chip: &mut Chip) -> Box<Configuration> {
        let slots = chip.bytes[LAYOUT.base as usize..END as usize].to_vec();
        let mut config = Box::new(Configuration::new());
        Store::new(chip).boot(&mut config, &slots);
        config
    }

    fn keep(chip: &mut Chip, layer: u8) -> SaveState {
        let slots = chip.bytes[LAYOUT.base as usize..END as usize].to_vec();
        let mut config = Box::new(Configuration::new());
        let mut store = Store::new(chip);
        store.boot(&mut config, &slots);
        let key = u16::from(layer);
        config.model_mut().set_keys(7, &[key]).unwrap();
        block_on(store.save(&config))
    }

    #[test]
    fn saves_survive_a_restart_and_touch_only_the_slots() {
        let mut chip = chip();
        assert_eq!(boot(&mut chip).save_state, SaveState::Ready);
        for key in 4..9 {
            assert_eq!(keep(&mut chip, key), SaveState::Saved);
            let config = boot(&mut chip);
            assert_eq!(config.save_state, SaveState::Loaded);
            assert_eq!(config.model().key(7), Some(key.into()));
        }
        assert!(
            chip.bytes[..LAYOUT.base as usize]
                .iter()
                .all(|&b| b == 0xa5)
        );
        assert!(chip.bytes[END as usize..].iter().all(|&b| b == 0xa5));
    }

    #[test]
    fn every_word_aligned_record_tail_round_trips_without_changing_its_length() {
        let mut chip = chip();
        let mut config = Box::new(Configuration::new());
        config.model_mut().set_macros(0, &[0; 2048]).unwrap();
        for at in (0..256).step_by(4) {
            config.model_mut().set_macros(at, &[1]).unwrap();
            let mut expected = [0; MAX_RECORD];
            let len = config.model().encode_record(&mut expected).unwrap();
            let mut store = Store::new(&mut chip);
            assert_eq!(block_on(store.save(&config)), SaveState::Saved);
            let start = (LAYOUT.base + PAYLOAD) as usize;
            let end = start + len;
            assert_eq!(chip.bytes[start..end], expected[..len]);
            assert!(
                chip.bytes[end..end.next_multiple_of(8)]
                    .iter()
                    .all(|&b| b == 0xff)
            );
            let loaded = boot(&mut chip);
            assert_eq!(loaded.save_state, SaveState::Loaded);
            let mut actual = [0; MAX_RECORD];
            assert_eq!(loaded.model().encode_record(&mut actual), Ok(len));
            assert_eq!(expected[..len], actual[..len]);
        }
    }

    #[test]
    fn a_cut_save_leaves_the_old_or_the_new_settings() {
        let mut saved = chip();
        assert_eq!(keep(&mut saved, 4), SaveState::Saved);
        let len = Configuration::new().model().encode_part(0, &mut []);
        let steps = len.next_multiple_of(8) / 2 + 4 + 12;
        for budget in (0..40)
            .chain((40..steps - 40).step_by(97))
            .chain(steps - 40..=steps)
        {
            let mut chip = Chip {
                bytes: saved.bytes.clone(),
                budget,
            };
            let state = keep(&mut chip, 5);
            let config = boot(&mut chip);
            assert_eq!(config.save_state, SaveState::Loaded);
            let expected = if budget == steps { 5 } else { 4 };
            assert_eq!(config.model().key(7), Some(expected), "{budget} of {steps}");
            assert_eq!(state == SaveState::Saved, budget == steps);
        }
    }
}
