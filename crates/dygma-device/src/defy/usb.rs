//! USB identity and descriptors captured from the stock Defy Wireless Neuron.

pub const VENDOR: u16 = keyboards::DYGMA_DEFY.usb_vendor;
pub const APPLICATION: u16 = keyboards::DYGMA_DEFY.usb_product;
pub const LOADER: u16 = 0x0013;
pub const RELEASE: u16 = 0x0100;
pub const MANUFACTURER: &str = "DYGMA";
pub const PRODUCT: &str = "DEFY";
/// The N2 loader reports twelve zeros instead of the chip serial.
pub const LOADER_SERIAL: &str = "000000000000";

pub const REPORT_DESCRIPTOR: &[u8; 236] =
    include_bytes!("../../../../fixtures/defy-usb/report_descriptor.bin");
pub const DESCRIPTORS: &[u8; 118] = include_bytes!("../../../../fixtures/defy-usb/descriptors.bin");
pub const LOADER_DESCRIPTORS: &[u8; 93] =
    include_bytes!("../../../../fixtures/defy-usb/bootloader-descriptors.bin");
