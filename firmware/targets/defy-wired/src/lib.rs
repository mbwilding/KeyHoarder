#![no_std]
pub mod halves;

use embedded_storage_async::nor_flash::NorFlash;
use keyboard_settings::{Configuration, MAX_RECORD, SaveState};
use keyboards::BOARD;
use settings_store::{Found, Layout};
use usb_composite::{Identity, Platform};

pub use dygma_device::defy::wired::FLASH_SIZE;
use dygma_device::defy::wired::{SETTINGS_OFFSET, SLOT_SIZE};
const SLOTS: Layout = Layout {
    base: SETTINGS_OFFSET,
    slot_size: SLOT_SIZE,
};
const _: () = assert!(MAX_RECORD <= SLOTS.capacity());
const _: () = assert!(SLOTS.base + 2 * SLOTS.slot_size <= FLASH_SIZE as u32 - 4096);

pub struct Controller<F> {
    flash: F,
    current: Option<Found>,
}

impl<F: NorFlash> Controller<F> {
    pub async fn boot(mut flash: F, settings: &mut Configuration) -> Self {
        let mut record = [0; MAX_RECORD];
        let mut current = None;
        settings.save_state = match settings_store::load(&mut flash, SLOTS, &mut record).await {
            Ok(Some(found)) => {
                current = Some(found);
                match settings.model_mut().load_record(&record[..found.len]) {
                    Ok(_) => SaveState::Loaded,
                    Err(_) => SaveState::Failed,
                }
            }
            Ok(None) => SaveState::Ready,
            Err(_) => SaveState::Failed,
        };
        Self { flash, current }
    }
}

impl<F: NorFlash> Platform for Controller<F> {
    const SELF_POWERED: bool = false;
    fn identity(&self) -> Identity {
        Identity {
            vendor: BOARD.vendor,
            model: BOARD.model,
            board: "neuron-wired",
            version: keyboards::VERSION,
            rows: BOARD.rows,
            columns: BOARD.columns,
        }
    }
    async fn save(&mut self, config: &mut Configuration) -> SaveState {
        let mut record = [0; MAX_RECORD];
        let Ok(len) = config.model().encode_record(&mut record) else {
            return SaveState::Failed;
        };
        match settings_store::save(&mut self.flash, SLOTS, self.current, &record[..len]).await {
            Ok(found) => {
                self.current = Some(found);
                SaveState::Saved
            }
            Err(_) => SaveState::Failed,
        }
    }
}

#[cfg(test)]
mod tests;
