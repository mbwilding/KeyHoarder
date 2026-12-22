//! Facts about the Defy Wireless Neuron and its stock 2.6.0 firmware.

pub mod memory;
pub mod n2;
pub mod trial;
pub mod usb;

/// Help text of the stock 2.6.0 Neuron, in its original grouping.
pub const FOCUS_HELP: &str = include_str!("../../../fixtures/defy-usb/focus-help.txt");
