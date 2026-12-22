use crate::store::Store;
use embedded_storage::nor_flash::NorFlash;
use keyboard_settings::{Configuration, SaveState};
use keyboards::BOARD;
use usb_composite::{Identity, Platform, SessionPower};

pub struct Controller<F> {
    pub store: Store<F>,
    #[cfg(all(target_arch = "arm", feature = "rom-dfu"))]
    pub enter_dfu: fn() -> !,
    #[cfg(all(target_arch = "arm", feature = "ignition"))]
    pub loader_pins: (
        embassy_stm32::Peri<'static, embassy_stm32::peripherals::PA9>,
        embassy_stm32::Peri<'static, embassy_stm32::peripherals::PA8>,
    ),
}

impl<F: NorFlash> Platform for Controller<F> {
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

    #[cfg(all(target_arch = "arm", feature = "rom-dfu"))]
    async fn enter_loader_from_key(&mut self) {
        (self.enter_dfu)()
    }

    #[cfg(all(target_arch = "arm", feature = "ignition"))]
    async fn enter_loader_from_key(&mut self) {
        use embassy_stm32::gpio::{Level, Output, Speed};
        let (a9, a8) = &mut self.loader_pins;
        let mut charge = Output::new(a9.reborrow(), Level::High, Speed::Low);
        let _sense = Output::new(a8.reborrow(), Level::High, Speed::Low);
        embassy_time::block_for(embassy_time::Duration::from_millis(500));
        charge.set_low();
        cortex_m::peripheral::SCB::sys_reset();
    }

    async fn save(&mut self, config: &mut Configuration) -> SaveState {
        self.store.save(config).await
    }
}

/// The Controller takes its power from the bus, so a session never waits for a supply.
pub struct BusPowered;

impl SessionPower for BusPowered {
    fn begin_session(&self) -> bool {
        true
    }

    fn take_removal(&self) -> bool {
        false
    }
}
