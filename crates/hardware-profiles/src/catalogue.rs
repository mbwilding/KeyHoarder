use super::{Controller, Loader, Profile, dygma, nice_nano, stm32};

impl Controller {
    pub(super) const fn profile(self) -> Profile {
        match self {
            Self::NiceNanoV2 => nice_nano::profile(),
            Self::NeuronWireless => dygma::wireless(),
            Self::NeuronWired => dygma::wired(),
            Self::Stm32f303RomDfu => stm32::profile(Loader::RomDfu, [5, 16]),
            Self::Stm32f303Ignition => stm32::profile(Loader::Ignition, [5, 12]),
        }
    }
}
