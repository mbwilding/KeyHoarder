//! Device access. The app queues encoded requests on a [`Port`] and every reply comes back
//! through its continuation, in order. Platform transports only move bytes.

#[cfg(target_os = "android")]
pub mod android;
pub mod display;
pub mod loader;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
pub mod sim;
#[cfg(target_arch = "wasm32")]
pub mod web;

use crate::app::State;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    #[cfg(not(target_arch = "wasm32"))]
    pub path: std::path::PathBuf,
    #[cfg(target_arch = "wasm32")]
    pub slot: usize,
    pub name: String,
    pub bluetooth: bool,
    pub id: Option<(u16, u16)>,
}

impl Found {
    pub fn connection_label(&self) -> &'static str {
        if self.bluetooth {
            tr!("special.bluetooth")
        } else {
            "USB"
        }
    }

    pub fn description(&self) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        return self.connection_label().to_owned();
        #[cfg(target_arch = "wasm32")]
        tr!(
            "device.connection_keyboard_slot",
            connection = self.connection_label(),
            slot = self.slot + 1
        )
    }
}

pub type Reply = Result<Vec<u8>, String>;
pub type Then = Box<dyn FnOnce(&mut State, Reply) + Send>;

pub struct Job {
    pub message: Vec<u8>,
    pub timeout_ms: u32,
    pub then: Then,
}

#[derive(Default)]
pub enum Port {
    #[default]
    Closed,
    /// The built in simulated keyboard, answered inline.
    Sim(Box<sim::Sim>),
    #[cfg(not(target_arch = "wasm32"))]
    Native(native::Worker),
    #[cfg(target_arch = "wasm32")]
    Web,
}

impl Port {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Closed)
    }
}

/// Whether this build and environment can reach a real keyboard.
pub fn supported() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::supported() || web::bluetooth_supported();
    #[cfg(not(target_arch = "wasm32"))]
    cfg!(any(desktop, target_os = "android"))
}

pub fn usb_supported() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::supported();
    #[cfg(not(target_arch = "wasm32"))]
    supported()
}
