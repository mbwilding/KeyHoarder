use crate::{Neuron, Platform};
use dygma_device::defy::memory::{SETTINGS_START, SLOT_SIZE};
use embedded_storage_async::nor_flash::NorFlash;
use keyboard_settings::{Configuration, MAX_RECORD, SaveState};
use settings_store::{Found, Layout};

const LAYOUT: Layout = Layout {
    base: SETTINGS_START,
    slot_size: SLOT_SIZE,
};

pub struct Storage<F> {
    flash: F,
    current: Option<Found>,
}

impl<F: NorFlash> Storage<F> {
    pub async fn load_for(
        mut flash: F,
        settings: &mut Configuration,
        docked: bool,
    ) -> Option<Self> {
        let mut data = [0; MAX_RECORD];
        let current = settings_store::load(&mut flash, LAYOUT, &mut data)
            .await
            .ok()?;
        if let Some(record) = current {
            settings
                .model_mut()
                .load_record(data.get(..record.len)?)
                .ok()?;
        }
        settings.save_state = if docked {
            SaveState::Disabled
        } else if current.is_some() {
            SaveState::Loaded
        } else {
            SaveState::Ready
        };
        Some(Self { flash, current })
    }
}

impl<F: NorFlash> Platform for Storage<F> {
    fn identity(&self) -> usb_composite::Identity {
        Neuron::default().identity()
    }
    async fn save(&mut self, settings: &mut Configuration) -> SaveState {
        let mut data = [0; MAX_RECORD];
        let Ok(len) = settings.model().encode_record(&mut data) else {
            return SaveState::Failed;
        };
        match settings_store::save(&mut self.flash, LAYOUT, self.current, &data[..len]).await {
            Ok(found) => {
                self.current = Some(found);
                SaveState::Saved
            }
            Err(_) => SaveState::Failed,
        }
    }
}

#[cfg(target_arch = "arm")]
pub fn permitted(address: u32, len: usize) -> bool {
    readable(address, len) && crate::nvmc::power_check::<true>().is_ok()
}

#[cfg(target_arch = "arm")]
pub fn peers_permitted(address: u32, len: usize) -> bool {
    crate::nvmc::contains::<true>(address, len) && crate::nvmc::power_check::<true>().is_ok()
}

#[cfg(target_arch = "arm")]
pub fn readable(address: u32, len: usize) -> bool {
    crate::nvmc::contains::<false>(address, len)
}

pub fn flash_result(event: u32) -> Option<bool> {
    match event {
        2 => Some(true),
        3 => Some(false),
        _ => None,
    }
}
#[cfg(test)]
mod tests;
