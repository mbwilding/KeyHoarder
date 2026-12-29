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
    Moonlander,
    VoyagerClassic,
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

impl Controller {
    pub const fn mcu(self) -> Mcu {
        match self {
            Self::NiceNanoV2 => Mcu::Nrf52840,
            Self::NeuronWireless => Mcu::Nrf52833,
            Self::NeuronWired => Mcu::Rp2040,
            Self::Moonlander | Self::VoyagerClassic => Mcu::Stm32f303cc,
        }
    }

    pub const fn loader(self) -> Loader {
        match self {
            Self::NiceNanoV2 => Loader::NiceNanoUf2,
            Self::NeuronWireless => Loader::FocusN2,
            Self::NeuronWired => Loader::FocusUf2,
            Self::Moonlander => Loader::RomDfu,
            Self::VoyagerClassic => Loader::Ignition,
        }
    }

    pub const fn package(self) -> &'static str {
        match self {
            Self::NiceNanoV2 => "nice-nano-split",
            Self::NeuronWireless => "dygma-neuron-wireless",
            Self::NeuronWired => "dygma-neuron-wired",
            Self::Moonlander | Self::VoyagerClassic => "stm32f303",
        }
    }

    pub fn features(self, board: &str, display: Option<Display>) -> &'static [&'static str] {
        match self {
            Self::NiceNanoV2 => match (board, display) {
                ("left", Some(Display::NiceView)) => &["device", "left", "nice-view"],
                ("left", None) => &["device", "left"],
                (_, Some(Display::NiceView)) => &["device", "nice-view"],
                (_, None) => &["device"],
            },
            Self::Moonlander => &["device", "rom-dfu", "expander-a7-high"],
            Self::VoyagerClassic => &["device", "ignition"],
            _ => &["device"],
        }
    }

    pub fn supports(
        self,
        board: &str,
        shield: Option<Shield>,
        display: Option<Display>,
        matrix: [u8; 2],
    ) -> bool {
        if display.is_some() && self != Self::NiceNanoV2 {
            return false;
        }
        match self {
            Self::NiceNanoV2 => {
                matches!(board, "left" | "right") && shield.is_some() && matrix == [4, 12]
            }
            Self::NeuronWireless => {
                board == "neuron-wireless" && shield.is_none() && matrix == [5, 16]
            }
            Self::NeuronWired => board == "neuron-wired" && shield.is_none() && matrix == [5, 16],
            Self::Moonlander => board == "stm32f303" && shield.is_none() && matrix == [5, 16],
            Self::VoyagerClassic => board == "stm32f303" && shield.is_none() && matrix == [5, 12],
        }
    }

    pub const fn check_stack(self) -> bool {
        matches!(self.mcu(), Mcu::Rp2040 | Mcu::Stm32f303cc)
    }
}

pub mod neuron_wired {
    pub const FLASH: u32 = 0x1000_0000;
    pub const FLASH_SIZE: usize = 2 * 1024 * 1024;
    pub const SETTINGS_OFFSET: u32 = 0x1e0000;
    pub const SLOT_SIZE: u32 = 16384;
    pub const UF2_FAMILY: u32 = 0xe48b_ff56;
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
