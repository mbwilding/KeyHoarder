use keyboard_settings::Configuration;

/// Board services the USB runtime reaches through the configuration.
pub trait Platform {
    fn prepare(&mut self, _config: &mut Configuration) {}

    fn session(&mut self, _config: &mut Configuration) {}

    fn loader_available(&self) -> bool {
        false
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

impl Platform for NoPlatform {}
