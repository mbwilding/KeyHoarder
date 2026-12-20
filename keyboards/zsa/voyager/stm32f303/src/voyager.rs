use keyboards::BOARD;
use usb_composite::{Identity, Platform, SessionPower};

#[derive(Default)]
pub struct Voyager;

impl Platform for Voyager {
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
