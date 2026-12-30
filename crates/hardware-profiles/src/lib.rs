#![no_std]
#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mcu {
    Nrf52833,
    Nrf52840,
    Rp2040,
    Stm32f303cc,
}

impl Mcu {
    pub const fn target(self) -> &'static str {
        match self {
            Self::Rp2040 => "thumbv6m-none-eabi",
            _ => "thumbv7em-none-eabihf",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
pub enum Controller {
    #[cfg_attr(feature = "serde", serde(rename = "nice-nano-v2"))]
    NiceNanoV2,
    NeuronWireless,
    NeuronWired,
    #[cfg_attr(
        feature = "serde",
        serde(rename = "stm32f303-rom-dfu", alias = "moonlander")
    )]
    Stm32f303RomDfu,
    #[cfg_attr(
        feature = "serde",
        serde(rename = "stm32f303-ignition", alias = "voyager-classic")
    )]
    Stm32f303Ignition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
pub enum Shield {
    #[cfg_attr(feature = "serde", serde(rename = "corne-5col"))]
    Corne5,
    #[cfg_attr(feature = "serde", serde(rename = "corne-6col"))]
    Corne6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
pub enum Display {
    NiceView,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum DisplayMode {
    #[default]
    Dark,
    Light,
}

impl Shield {
    pub fn fits(self, positions: impl ExactSizeIterator<Item = [u8; 2]>) -> bool {
        let columns = self.columns();
        positions.len() == 6 * (columns + 1)
            && positions.into_iter().all(|[row, column]| {
                let width = if row == 3 { 3 } else { columns as u8 };
                row < 4 && (6 - width..6 + width).contains(&column)
            })
    }

    pub const fn columns(self) -> usize {
        match self {
            Self::Corne5 => 5,
            Self::Corne6 => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loader {
    NiceNanoUf2,
    FocusN2,
    FocusUf2,
    RomDfu,
    Ignition,
}

mod catalogue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
pub enum InstallDriver {
    FocusN2,
    FocusUf2,
    Stm32Dfu,
}

pub struct Scanner {
    pub replace: &'static str,
    pub suffix: &'static str,
    pub rf: bool,
}

pub struct Installer {
    pub driver: InstallDriver,
    pub alternate_suffix: Option<&'static str>,
    pub scanner: Option<Scanner>,
}

#[derive(Clone, Copy)]
pub struct WiringLimits {
    pub rows: u8,
    pub columns: u8,
    pub channels: u8,
}

#[derive(Clone, Copy, Default)]
pub struct Capabilities {
    pub audio: bool,
    pub battery: bool,
    pub bluetooth: bool,
    pub lighting: bool,
    pub rf: bool,
}

struct Profile {
    capabilities: Capabilities,
    wiring: Option<WiringLimits>,
    mcu: Mcu,
    loader: Loader,
    package: &'static str,
    matrix: [u8; 2],
    boards: &'static [&'static str],
    shield: bool,
    displays: &'static [Display],
    installer: Option<Installer>,
    uf2: bool,
}

impl Controller {
    pub const fn mcu(self) -> Mcu {
        self.profile().mcu
    }

    pub const fn loader(self) -> Loader {
        self.profile().loader
    }

    pub const fn package(self) -> &'static str {
        self.profile().package
    }

    pub const fn installer(self) -> Option<Installer> {
        self.profile().installer
    }

    pub const fn capabilities(self) -> Capabilities {
        self.profile().capabilities
    }

    pub const fn wiring(self) -> Option<WiringLimits> {
        self.profile().wiring
    }

    pub const fn paired_uf2(self) -> bool {
        matches!(self.loader(), Loader::NiceNanoUf2)
    }

    pub const fn supports_screens(self) -> bool {
        !self.profile().displays.is_empty()
    }

    pub const fn uf2(self) -> bool {
        self.profile().uf2
    }

    pub fn supports(
        self,
        board: &str,
        shield: Option<Shield>,
        display: Option<Display>,
        matrix: [u8; 2],
    ) -> bool {
        let profile = self.profile();
        profile.boards.contains(&board)
            && profile.matrix == matrix
            && profile.shield == shield.is_some()
            && display.is_none_or(|screen| profile.displays.contains(&screen))
    }

    pub const fn check_stack(self) -> bool {
        matches!(self.mcu(), Mcu::Rp2040 | Mcu::Stm32f303cc)
    }
}

pub mod zsa_stm32f303 {
    pub const FLASH: u32 = 0x0800_0000;
    pub const AFTER_IGNITION: u32 = FLASH + 0x2000;
    pub const SETTINGS: u32 = FLASH + 0x1c000;
    pub const END: u32 = FLASH + 0x40000;
    pub const PAGE: u32 = 2048;

    pub const fn application(loader: super::Loader) -> Option<u32> {
        match loader {
            super::Loader::RomDfu => Some(FLASH),
            super::Loader::Ignition => Some(AFTER_IGNITION),
            _ => None,
        }
    }
}

pub mod nice_nano {
    pub const APPLICATION: u32 = 0x26000;
    pub const SETTINGS: u32 = 0x90000;
    pub const SLOT_SIZE: u32 = 0x2000;
    pub const BONDS: u32 = SETTINGS + 2 * SLOT_SIZE;
    pub const PAIRING: u32 = 0x97000;
    pub const RAM: u32 = 0x2000_8000;
    pub const RAM_END: u32 = 0x2004_0000;
    pub const UF2_FAMILY: u32 = 0xada5_2840;
}

/// Pro Micro connector pins available to the switch matrix.
pub struct MatrixPins<P> {
    pub d4: P,
    pub d5: P,
    pub d6: P,
    pub d7: P,
    pub d14: P,
    pub d15: P,
    pub d18: P,
    pub d19: P,
    pub d20: P,
    pub d21: P,
}
