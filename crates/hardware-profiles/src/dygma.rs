use super::*;

pub(super) fn switch_off(cabled: bool, status: Option<u8>, level: Option<u8>) -> bool {
    cabled && status == Some(2) && level == Some(1)
}

const fn side(index: usize, wired: bool) -> Part {
    Part {
        id: if index == 0 { "left" } else { "right" },
        label: if index == 0 {
            "Left scanner"
        } else {
            "Right scanner"
        },
        report: Report::Side(index),
        build: Build::Companion {
            package: "defy-half",
            binary: "half-layout",
            features: if wired {
                "layout"
            } else {
                "layout,dock-budget,mixed-budget"
            },
            mcu: Mcu::Rp2040,
        },
        rename: Some(if wired {
            ("-neuron", "-halves")
        } else {
            ("", "-keyscanner")
        }),
    }
}

pub(super) const fn wireless() -> Profile {
    Profile {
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
            permissions: &[
                Permission::Serial,
                Permission::LoaderSerial,
                Permission::LoaderHid,
                Permission::LoaderUsb,
            ],
            split_rf: Some(true),
        }),
        uf2: false,
        shared_usb: false,
        battery_reading: BatteryReading::Switch,
        features: |_, _| &["device"],
        parts: const {
            &[
                Part {
                    id: "controller",
                    label: "Neuron",
                    report: Report::Controller,
                    build: Build::Sealed,
                    rename: None,
                },
                side(0, false),
                side(1, false),
            ]
        },
    }
}
pub(super) const fn wired() -> Profile {
    Profile {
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
            permissions: &[Permission::Serial],
            split_rf: Some(false),
        }),
        uf2: true,
        shared_usb: false,
        battery_reading: BatteryReading::Standard,
        features: |_, _| &["device"],
        parts: const {
            &[
                Part {
                    id: "controller",
                    label: "Neuron",
                    report: Report::Controller,
                    build: Build::Uf2,
                    rename: None,
                },
                side(0, true),
                side(1, true),
            ]
        },
    }
}
