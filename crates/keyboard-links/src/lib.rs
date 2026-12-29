#![no_std]
#![forbid(unsafe_code)]

pub mod battery;
mod inputs;
pub mod pairing;
pub use inputs::{Inputs, Radio, Wired};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    Half(Side),
    Update,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Cable,
    Radio,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub link: Link,
    pub connected: bool,
    pub level: Option<u8>,
    #[cfg(feature = "voltage")]
    pub millivolts: u16,
    pub status: Option<u8>,
    pub version: Option<u32>,
}

impl Info {
    pub const fn new() -> Self {
        Self {
            link: Link::Cable,
            connected: false,
            level: None,
            #[cfg(feature = "voltage")]
            millivolts: 0,
            status: None,
            version: None,
        }
    }

    pub fn wired(&self) -> bool {
        self.connected && self.link == Link::Cable
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Telemetry {
    pub left: Info,
    pub right: Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Usb,
    Bluetooth { slot: u8, rssi_dbm: Option<i8> },
}

pub const LAYER_NAME_BYTES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub host: Host,
    pub online: bool,
    pub layer: u8,
    pub layer_name: [u8; LAYER_NAME_BYTES],
    pub locks: u8,
    pub halves: Telemetry,
}

impl Telemetry {
    #[cfg(feature = "voltage")]
    pub fn millivolts(self) -> [u16; 2] {
        [self.left.millivolts, self.right.millivolts]
    }

    pub const fn new() -> Self {
        Self {
            left: Info::new(),
            right: Info::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    One,
    Two,
}

impl Port {
    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy)]
pub enum Sample {
    Keys,
    Level(u8, u16),
    Status(Option<u8>),
    Disconnect,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum SettingsPages {
    #[default]
    Unknown,
    ReadFailed,
    Scanned {
        loader: u32,
        blank: [bool; 2],
    },
}
