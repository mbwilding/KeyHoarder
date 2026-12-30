use super::*;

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

pub(super) const fn profile(loader: Loader, matrix: [u8; 2]) -> Profile {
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
            permissions: &[Permission::LoaderUsb],
            split_rf: None,
        }),
        uf2: false,
        shared_usb: false,
        battery_reading: BatteryReading::Standard,
        parts: &[Part {
            id: "controller",
            label: "Controller",
            report: Report::Controller,
            build: Build::Application,
            rename: None,
        }],
        features: match loader {
            Loader::RomDfu => |_, _| &["device", "rom-dfu", "expander-a7-high"],
            Loader::Ignition => |_, _| &["device", "ignition"],
            _ => unreachable!(),
        },
    }
}
