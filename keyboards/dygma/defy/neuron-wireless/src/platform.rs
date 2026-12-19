use focus_protocol::Focus;

/// Board services the USB runtime reaches through Focus.
pub trait Platform {
    fn prepare(&mut self, _focus: &mut Focus) {}

    fn session(&mut self, _focus: &mut Focus) {}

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
        _focus: &mut Focus,
    ) -> impl Future<Output = focus_protocol::image::SaveState> {
        async { focus_protocol::image::SaveState::Disabled }
    }

    #[cfg(feature = "key-confirm")]
    fn now_ms(&self) -> u64 {
        0
    }
}

#[derive(Default)]
pub struct NoPlatform;

impl Platform for NoPlatform {}
