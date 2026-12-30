use crate::SessionPower;
use keyboard_settings::Configuration;

/// Where a client finds this keyboard: `keyboards/<vendor>/<model>/` and the firmware binary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub vendor: &'static str,
    pub model: &'static str,
    pub board: &'static str,
    pub version: &'static str,
    pub rows: u8,
    pub columns: u8,
}

/// Board services the USB runtime reaches through the configuration.
pub trait Platform {
    const USB_RELEASE: u16 = 0x0100;
    const SELF_POWERED: bool = true;

    fn identity(&self) -> Identity;

    fn diagnostic<'s>(
        &self,
        _kind: config_protocol::Diagnostic,
        _out: &'s mut [u8; config_protocol::MAX_CHUNK],
    ) -> config_protocol::Response<'s> {
        config_protocol::Response::Rejected(config_protocol::Reason::Unsupported)
    }

    fn prepare(&mut self, _config: &mut Configuration) {}

    fn loader_available(&self) -> bool {
        false
    }

    #[cfg(feature = "maintenance")]
    fn maintenance(&self) -> Option<crate::service::Policy> {
        None
    }

    #[cfg(feature = "maintenance")]
    fn drain_reply(&self) -> impl Future<Output = ()> {
        async {}
    }

    #[cfg(feature = "loader-key")]
    fn enter_loader_from_key(&mut self) -> impl Future<Output = ()> {
        async {
            if self.loader_available() {
                self.enter_loader().await;
            }
        }
    }

    /// Returns only when the loader refused, after which it is no longer available.
    fn enter_loader(&mut self) -> impl Future<Output = ()> {
        async {}
    }

    #[cfg(feature = "first-save")]
    fn save(
        &mut self,
        _config: &mut Configuration,
    ) -> impl Future<Output = keyboard_settings::SaveState> {
        async { keyboard_settings::SaveState::Disabled }
    }

    #[cfg(feature = "key-confirm")]
    fn now_ms(&self) -> u64 {
        0
    }
}

#[derive(Default)]
pub struct NoPlatform;

impl Platform for NoPlatform {
    fn identity(&self) -> Identity {
        Identity {
            vendor: "none",
            model: "none",
            board: "none",
            version: keyboards::VERSION,
            rows: keyboards::BOARD.rows,
            columns: keyboards::BOARD.columns,
        }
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
