use super::{
    Capabilities, Controller, Display, InstallDriver, Installer, Loader, Mcu, Profile, Scanner,
};

const fn stm32(loader: Loader, matrix: [u8; 2]) -> Profile {
    Profile {
        wiring: Some(super::WiringLimits {
            rows: 6,
            columns: 7,
            channels: 144,
        }),
        capabilities: Capabilities {
            audio: true,
            battery: false,
            bluetooth: false,
            lighting: true,
            rf: false,
        },
        mcu: Mcu::Stm32f303cc,
        loader,
        package: "stm32f303",
        matrix,
        boards: &["stm32f303"],
        shield: false,
        displays: &[],
        installer: Some(Installer {
            driver: InstallDriver::Stm32Dfu,
            alternate_suffix: Some(""),
            scanner: None,
        }),
        uf2: false,
    }
}

impl Controller {
    pub(super) const fn profile(self) -> Profile {
        match self {
            Self::NiceNanoV2 => Profile {
                wiring: None,
                capabilities: Capabilities {
                    audio: false,
                    battery: true,
                    bluetooth: true,
                    lighting: false,
                    rf: false,
                },
                mcu: Mcu::Nrf52840,
                loader: Loader::NiceNanoUf2,
                package: "nice-nano-split",
                matrix: [4, 12],
                boards: &["left", "right"],
                shield: true,
                displays: &[Display::NiceView],
                installer: None,
                uf2: true,
            },
            Self::NeuronWireless => Profile {
                wiring: None,
                capabilities: Capabilities {
                    audio: false,
                    battery: true,
                    bluetooth: true,
                    lighting: true,
                    rf: true,
                },
                mcu: Mcu::Nrf52833,
                loader: Loader::FocusN2,
                package: "dygma-neuron-wireless",
                matrix: [5, 16],
                boards: &["neuron-wireless"],
                shield: false,
                displays: &[],
                installer: Some(Installer {
                    driver: InstallDriver::FocusN2,
                    alternate_suffix: None,
                    scanner: Some(Scanner {
                        replace: "",
                        suffix: "-keyscanner",
                        rf: true,
                    }),
                }),
                uf2: false,
            },
            Self::NeuronWired => Profile {
                wiring: None,
                capabilities: Capabilities {
                    audio: false,
                    battery: false,
                    bluetooth: false,
                    lighting: true,
                    rf: false,
                },
                mcu: Mcu::Rp2040,
                loader: Loader::FocusUf2,
                package: "dygma-neuron-wired",
                matrix: [5, 16],
                boards: &["neuron-wired"],
                shield: false,
                displays: &[],
                installer: Some(Installer {
                    driver: InstallDriver::FocusUf2,
                    alternate_suffix: Some("-neuron"),
                    scanner: Some(Scanner {
                        replace: "-neuron",
                        suffix: "-halves",
                        rf: false,
                    }),
                }),
                uf2: true,
            },
            Self::Stm32f303RomDfu => stm32(Loader::RomDfu, [5, 16]),
            Self::Stm32f303Ignition => stm32(Loader::Ignition, [5, 12]),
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
            Self::Stm32f303RomDfu => &["device", "rom-dfu", "expander-a7-high"],
            Self::Stm32f303Ignition => &["device", "ignition"],
            Self::NeuronWireless | Self::NeuronWired => &["device"],
        }
    }
}
