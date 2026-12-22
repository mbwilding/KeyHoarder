#![forbid(unsafe_code)]

use keyboards::{Firmware, Keyboard};

pub mod dfu;
pub mod dygma;
pub mod restore;
#[cfg(target_arch = "wasm32")]
pub mod web;

mod package;
pub use package::Package;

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
}
