use crate::store::Store;
use embedded_storage::nor_flash::NorFlash;
use keyboard_settings::{Configuration, SaveState};
use keyboards::BOARD;
use usb_composite::{Identity, Platform, SessionPower};

pub struct Voyager<F> {
    pub store: Store<F>,
}

impl<F: NorFlash> Platform for Voyager<F> {
    const SELF_POWERED: bool = false;

    fn identity(&self) -> Identity {
        Identity {
            vendor: BOARD.vendor,
            model: BOARD.model,
            board: "stm32f303",
            version: env!("CARGO_PKG_VERSION"),
            rows: BOARD.rows,
            columns: BOARD.columns,
        }
    }

    async fn save(&mut self, config: &mut Configuration) -> SaveState {
        self.store.save(config).await
    }
}

/// The Voyager takes its power from the bus, so a session never waits for a supply.
pub struct BusPowered;

impl SessionPower for BusPowered {
    fn begin_session(&self) -> bool {
        true
    }

    fn take_removal(&self) -> bool {
        false
    }
}
