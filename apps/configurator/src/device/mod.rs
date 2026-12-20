//! Device access. The app queues encoded requests on a [`Port`] and every reply comes back
//! through its continuation, in order. Platform transports only move bytes.

pub mod loader;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
pub mod sim;
#[cfg(target_arch = "wasm32")]
pub mod web;

use crate::app::State;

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
    return web::supported();
    #[cfg(not(target_arch = "wasm32"))]
    cfg!(target_os = "linux")
}
