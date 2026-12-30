use super::*;

pub const APPLICATION: u32 = 0x26000;
pub const SETTINGS: u32 = 0x90000;
pub const SLOT_SIZE: u32 = 0x2000;
pub const BONDS: u32 = SETTINGS + 2 * SLOT_SIZE;
pub const PAIRING: u32 = 0x97000;
pub const RAM: u32 = 0x2000_8000;
pub const RAM_END: u32 = 0x2004_0000;
pub const UF2_FAMILY: u32 = 0xada5_2840;

pub(super) const fn profile() -> Profile {
    Profile {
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
        shared_usb: true,
        battery_reading: BatteryReading::Standard,
        parts: &[
            Part {
                id: "left",
                label: "Left controller",
                report: Report::Board,
                build: Build::Uf2,
                rename: None,
            },
            Part {
                id: "right",
                label: "Right controller",
                report: Report::Board,
                build: Build::Uf2,
                rename: None,
            },
        ],
        features: |board, display| match (board, display) {
            ("left", Some(Display::NiceView)) => &["device", "left", "nice-view"],
            ("left", None) => &["device", "left"],
            (_, Some(Display::NiceView)) => &["device", "nice-view"],
            (_, None) => &["device"],
        },
    }
}
