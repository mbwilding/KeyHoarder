//! The Defy Wireless Neuron's N2 loader as a script of exchanges, with no I/O of its own.
//! A transport sends each [`Op`] in order and reads the five byte acknowledgements.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use core::ops::Range;
use dygma_device::crc32;

pub const RF: usize = 0x27000;
pub const APP: usize = 0x2e000;
pub const PAGE: usize = 4096;
/// Keep the guard page, Bluetooth bonds and settings out of the erase span.
pub const LIMIT: usize = dygma_device::defy::memory::APP_LIMIT as usize;
/// USB identity of the loader's serial port.
pub const VENDOR_ID: u16 = 0x35ef;
pub const PRODUCT_ID: u16 = 0x0013;

const RAM: Range<u32> = 0x2000_0000..0x2002_0001;
const LOADER: &str = "C00077000,00006f54,080f9450#";
/// The MBR's loader address compared with `0x75000`, `0x77000` and erased.
const POINTERS: [(&str, bool); 3] = [
    ("C00000ff8,00000004,02b9676b#", false),
    ("C00000ff8,00000004,3af4218b#", true),
    ("C00000ff8,00000004,ffffffff#", false),
];
/// The radio host in front of the application, which an update never touches.
const RADIO: &str = "C00027000,00007000,ce26ae48#";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Empty,
    /// Not a whole number of words.
    Ragged,
    TooLarge,
    /// The first word is not a stack pointer in RAM.
    Stack,
    /// The second word is not a Thumb address inside the image.
    Reset,
}

impl Fault {
    pub fn text(self) -> &'static str {
        match self {
            Self::Empty => "The file is empty.",
            Self::Ragged => "The file is not a whole number of 32 bit words.",
            Self::TooLarge => "The image exceeds the space reserved for firmware.",
            Self::Stack => "The image does not start with a stack pointer in RAM.",
            Self::Reset => "The image's reset address lies outside it.",
        }
    }
}

/// An application image for `0x2E000`, checked before anything is erased.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image(Vec<u8>);

impl Image {
    /// Takes the raw application bytes as linked for [`APP`].
    pub fn from_bin(bytes: &[u8]) -> Result<Self, Fault> {
        if bytes.len() < 8 {
            return Err(Fault::Empty);
        }
        if !bytes.len().is_multiple_of(4) {
            return Err(Fault::Ragged);
        }
        let mut data = bytes.to_vec();
        // The loader writes one word past a page aligned image, so such an image carries it.
        if data.len().is_multiple_of(PAGE) {
            data.extend_from_slice(&[0xff; 4]);
        }
        if data.len() > LIMIT - APP {
            return Err(Fault::TooLarge);
        }
        let word =
            |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        if !RAM.contains(&word(0)) || !word(0).is_multiple_of(4) {
            return Err(Fault::Stack);
        }
        let reset = word(4) as usize;
        if reset & 1 == 0 || !(APP..APP + data.len()).contains(&(reset & !1)) {
            return Err(Fault::Reset);
        }
        Ok(Self(data))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn crc(&self) -> u32 {
        crc32(&self.0)
    }

    /// End of the pages the install erases.
    pub fn erase_end(&self) -> usize {
        (APP + self.0.len()).next_multiple_of(PAGE)
    }

    fn check(&self) -> String {
        format!("C{APP:08x},{:08x},{:08x}#", self.0.len(), self.crc())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Confirming the loader and its address.
    Loader,
    /// Confirming the radio host is the expected one.
    Radio,
    Erase,
    Write,
    Verify,
    Start,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Send `text` and require the acknowledgement `expect` within `seconds`.
    Ask {
        text: String,
        expect: bool,
        seconds: u8,
        stage: Stage,
    },
    /// Send this range of the image with no reply.
    Data(Range<usize>),
    /// Wait 300 ms for the last page to settle.
    Settle,
}

/// Every exchange of an install, in order. Nothing is erased unless the loader, its address
/// and the radio host all matched.
pub fn script(image: &Image) -> Vec<Op> {
    install(image, false)
}

/// First install requires the compatible S140 stack and preserves the reserved pages.
pub fn stock_script(image: &Image) -> Result<Vec<Op>, Fault> {
    if image.erase_end() > 0x53000 {
        return Err(Fault::TooLarge);
    }
    Ok(install(image, true))
}

fn install(image: &Image, stock: bool) -> Vec<Op> {
    let ask = |text: String, expect, seconds, stage| Op::Ask {
        text,
        expect,
        seconds,
        stage,
    };
    let mut ops = alloc::vec![ask(LOADER.into(), true, 2, Stage::Loader)];
    for (text, expect) in POINTERS {
        ops.push(ask(text.into(), expect, 2, Stage::Loader));
    }
    ops.push(ask(RADIO.into(), true, 2, Stage::Radio));
    if stock {
        ops.push(ask(
            "C00001000,00025634,f49eac19#".into(),
            true,
            2,
            Stage::Radio,
        ));
    }
    let length = image.erase_end() - APP;
    ops.push(ask(
        format!("E{APP:08x},{length:08x}#"),
        true,
        20,
        Stage::Erase,
    ));
    for (index, block) in image.0.chunks(PAGE).enumerate() {
        let (from, size) = (index * PAGE, block.len());
        ops.push(ask(format!("U{size:08x}#"), true, 1, Stage::Write));
        ops.push(Op::Data(from..from + size));
        ops.push(ask(
            format!("W{:08x},{size:08x}#", APP + from),
            true,
            1,
            Stage::Write,
        ));
    }
    ops.push(Op::Settle);
    ops.push(ask(image.check(), true, 2, Stage::Verify));
    ops.push(ask("S#".into(), true, 1, Stage::Start));
    ops
}

/// Reads an acknowledgement from the bytes received so far: `None` while it is incomplete,
/// `Some(Ok(acknowledged))` for a whole frame and `Some(Err(()))` for anything else.
pub fn reply(received: &[u8]) -> Option<Result<bool, ()>> {
    const ACK: &[u8] = b"ACK\r\n";
    const ERR: &[u8] = b"ERR\r\n";
    match received {
        frame if frame == ACK => Some(Ok(true)),
        frame if frame == ERR => Some(Ok(false)),
        part if ACK.starts_with(part) || ERR.starts_with(part) => None,
        _ => Some(Err(())),
    }
}

/// What a failed exchange means for the keyboard.
pub fn failure(stage: Stage) -> &'static str {
    match stage {
        Stage::Loader => {
            "The loader is not the expected one. The Neuron application was not erased."
        }
        Stage::Radio => {
            "The radio firmware is not the expected one. The Neuron application was not erased."
        }
        Stage::Erase => {
            "Erasing failed. The keyboard stays in its loader until an image is installed."
        }
        Stage::Write => "Writing failed. The keyboard stays in its loader; install again.",
        Stage::Verify => {
            "The written image failed its checksum and was not started. Install again."
        }
        Stage::Start => "The image was written and verified, but the start was not acknowledged.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(len: usize) -> Vec<u8> {
        let mut data = alloc::vec![0x5a; len];
        data[..4].copy_from_slice(&0x2002_0000u32.to_le_bytes());
        data[4..8].copy_from_slice(&0x0002_e101u32.to_le_bytes());
        data
    }

    #[test]
    fn stock_install_checks_the_stack_before_erasing() {
        let small = Image::from_bin(&image(PAGE + 8)).unwrap();
        let ops = stock_script(&small).unwrap();
        let update = script(&small);
        assert_eq!(&ops[..5], &update[..5]);
        assert_eq!(&ops[6..], &update[5..]);
        assert!(
            matches!(&ops[5], Op::Ask { text, expect: true, .. } if text == "C00001000,00025634,f49eac19#")
        );
        assert!(matches!(
            ops[6],
            Op::Ask {
                stage: Stage::Erase,
                ..
            }
        ));
        assert_eq!(
            stock_script(&Image::from_bin(&image(0x53000 - APP)).unwrap()),
            Err(Fault::TooLarge)
        );
    }

    #[test]
    fn images_are_checked_before_use() {
        assert_eq!(Image::from_bin(&[]), Err(Fault::Empty));
        assert_eq!(Image::from_bin(&image(4098)), Err(Fault::Ragged));
        assert_eq!(
            Image::from_bin(&image(LIMIT - APP + 4)),
            Err(Fault::TooLarge)
        );
        assert_eq!(Image::from_bin(&image(LIMIT - APP)), Err(Fault::TooLarge));
        let largest = Image::from_bin(&image(LIMIT - APP - 4)).unwrap();
        assert_eq!(largest.erase_end(), LIMIT);
        assert_eq!(
            largest.erase_end() + PAGE,
            dygma_device::defy::memory::BONDS.start as usize
        );
        let mut bad = image(64);
        bad[3] = 0x10;
        assert_eq!(Image::from_bin(&bad), Err(Fault::Stack));
        let mut bad = image(64);
        bad[4] = 0x00;
        assert_eq!(Image::from_bin(&bad), Err(Fault::Reset));
        let mut bad = image(64);
        bad[4..8].copy_from_slice(&0x0002_e041u32.to_le_bytes());
        assert_eq!(Image::from_bin(&bad), Err(Fault::Reset));
        let padded = Image::from_bin(&image(2 * PAGE)).unwrap();
        assert_eq!(padded.bytes().len(), 2 * PAGE + 4);
        assert_eq!(padded.erase_end(), APP + 3 * PAGE);
    }

    #[test]
    fn the_script_checks_then_erases_writes_verifies_and_starts() {
        let image = Image::from_bin(&image(PAGE + 8)).unwrap();
        let ops = script(&image);
        let asks: Vec<(&str, bool)> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Ask { text, expect, .. } => Some((text.as_str(), *expect)),
                _ => None,
            })
            .collect();
        let check = format!("C0002e000,00001008,{:08x}#", image.crc());
        assert_eq!(
            asks,
            [
                (LOADER, true),
                (POINTERS[0].0, false),
                (POINTERS[1].0, true),
                (POINTERS[2].0, false),
                (RADIO, true),
                ("E0002e000,00002000#", true),
                ("U00001000#", true),
                ("W0002e000,00001000#", true),
                ("U00000008#", true),
                ("W0002f000,00000008#", true),
                (check.as_str(), true),
                ("S#", true),
            ]
        );
        let erase = ops
            .iter()
            .position(|op| {
                matches!(
                    op,
                    Op::Ask {
                        stage: Stage::Erase,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(erase, 5);
        assert_eq!(ops[7], Op::Data(0..PAGE));
        assert_eq!(ops[ops.len() - 3], Op::Settle);
    }

    #[test]
    fn replies_are_whole_frames_only() {
        assert_eq!(reply(b""), None);
        assert_eq!(reply(b"AC"), None);
        assert_eq!(reply(b"ACK\r\n"), Some(Ok(true)));
        assert_eq!(reply(b"ERR\r\n"), Some(Ok(false)));
        assert_eq!(reply(b"NO"), Some(Err(())));
        assert_eq!(reply(b"ACK\r\n!"), Some(Err(())));
    }
}
