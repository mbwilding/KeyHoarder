#![forbid(unsafe_code)]

use keyboards::{Firmware, Keyboard};

pub mod dfu;
pub mod dygma;
pub mod restore;
#[cfg(target_arch = "wasm32")]
pub mod web;

include!(concat!(env!("OUT_DIR"), "/images.rs"));

pub use keyboards::InstallDriver as Driver;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub keyboard: &'static Keyboard,
    pub firmware: &'static Firmware,
    pub profile: keyboards::FirstInstall,
}

pub fn targets() -> impl Iterator<Item = Target> {
    keyboards::ALL.iter().flat_map(|keyboard| {
        keyboard.firmware.iter().filter_map(move |firmware| {
            Some(Target {
                keyboard,
                firmware,
                profile: firmware.first_install?,
            })
        })
    })
}

impl Target {
    pub fn loader(self) -> (u16, u16) {
        self.profile.loader_usb.into()
    }
    pub fn usb(self) -> (u16, u16) {
        (self.keyboard.usb_vendor, self.keyboard.usb_product)
    }
    pub fn image(self) -> Result<&'static [u8], String> {
        self.part(".bin")
    }
    pub(crate) fn part(self, suffix: &str) -> Result<&'static [u8], String> {
        let name = format!("{}{suffix}", self.firmware.artifact);
        IMAGES
            .iter()
            .find(|(id, _)| *id == name)
            .map(|(_, bytes)| *bytes)
            .ok_or_else(|| format!("Missing firmware image {name}."))
    }
}

#[test]
fn check_web_firmware() {
    if option_env!("KEYHOARDER_WEB_FIRMWARE").is_none() {
        return;
    }
    let count = keyboards::ALL
        .iter()
        .flat_map(|k| k.firmware)
        .filter(|f| f.first_install.is_some())
        .count();
    assert_eq!(targets().count(), count);
    for target in targets() {
        match target.profile.driver {
            Driver::FocusN2 => {
                dygma::package(target).unwrap();
            }
            _ => dfu::validate(target, target.image().unwrap()).unwrap(),
        }
    }
}
