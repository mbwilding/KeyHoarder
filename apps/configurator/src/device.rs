//! Device facts and wire decoding shared by the desktop and browser builds.

use dygma_device::defy::usb;

pub const VENDOR: u16 = usb::VENDOR;
pub const APPLICATION: u16 = usb::APPLICATION;
pub const LOADER: u16 = usb::LOADER;

/// The vendor defined HID collection. Browsers block the keyboard, mouse and consumer collections
/// but allow this one, so WebHID can open the keyboard without a driver.
pub const VENDOR_PAGE: u16 = 0xff00;
pub const RAW_REPORT: u8 = 5;

/// Compares the historical N2 loader code with its published CRC32. The loader only reads flash.
pub const LOADER_PROBE: &str = "C00077000,00006f54,080f9450#";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LensEvent {
    Layer(u8),
    Other { kind: u8, value: u8 },
}

impl LensEvent {
    /// Decodes a raw input report payload, without its report ID.
    pub fn decode(data: &[u8]) -> Option<Self> {
        match *data {
            [0xaa, 2, layer, ..] => Some(Self::Layer(layer)),
            [0xaa, kind, value, ..] => Some(Self::Other { kind, value }),
            _ => None,
        }
    }

    pub fn describe(self) -> String {
        match self {
            Self::Layer(layer) => format!("Layer {} active", u16::from(layer) + 1),
            Self::Other { kind, value } => format!("Lens event {kind} with value {value}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderReply {
    Ack,
    Err,
}

/// Recognises a complete loader reply. `None` means more bytes are needed or the frame is invalid.
pub fn loader_reply(bytes: &[u8]) -> Option<LoaderReply> {
    match bytes {
        b"ACK\r\n" => Some(LoaderReply::Ack),
        b"ERR\r\n" => Some(LoaderReply::Err),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_layer_and_other_lens_events() {
        assert_eq!(
            LensEvent::decode(&[0xaa, 2, 3, 0]),
            Some(LensEvent::Layer(3))
        );
        assert_eq!(
            LensEvent::decode(&[0xaa, 1, 7]),
            Some(LensEvent::Other { kind: 1, value: 7 })
        );
        assert_eq!(LensEvent::decode(&[0, 2, 3]), None);
        assert_eq!(LensEvent::decode(&[0xaa, 2]), None);
        assert_eq!(LensEvent::Layer(0).describe(), "Layer 1 active");
    }

    #[test]
    fn accepts_only_complete_loader_frames() {
        assert_eq!(loader_reply(b"ACK\r\n"), Some(LoaderReply::Ack));
        assert_eq!(loader_reply(b"ERR\r\n"), Some(LoaderReply::Err));
        assert_eq!(loader_reply(b"ACK"), None);
        assert_eq!(loader_reply(b"NAK\r\n"), None);
    }

    #[test]
    fn identifiers_match_the_firmware() {
        assert_eq!((VENDOR, APPLICATION, LOADER), (0x35ef, 0x0012, 0x0013));
        assert!(
            dygma_device::defy::usb::REPORT_DESCRIPTOR
                .windows(8)
                .any(|w| w == [0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85])
        );
    }
}
