use super::Reply;
use core::fmt::Write;

pub(super) const WRITE: &[u8] = b"upgrade.keyscanner.sendWrite";

#[derive(Default)]
pub(super) enum Discard {
    #[default]
    Idle,
    Header {
        offset: u8,
        size: u32,
    },
    Body(u16),
    UntilReset,
}

impl Discard {
    pub(super) fn push(&mut self, byte: u8) -> bool {
        match self {
            Self::Idle | Self::UntilReset => return false,
            Self::Header { offset, size } => {
                if *offset >= 4 {
                    *size |= u32::from(byte) << ((*offset - 4) * 8);
                }
                *offset += 1;
                if *offset == 8 {
                    // Short writes can be padded to 256 bytes or sent without padding.
                    if *size != 256 {
                        *self = Self::UntilReset;
                        return true;
                    }
                    *self = Self::Body(256 + 4);
                }
            }
            Self::Body(1) => {
                *self = Self::Idle;
                return true;
            }
            Self::Body(n) => *n -= 1,
        }
        false
    }
}

pub(super) fn command(name: &str, args: &[u16], out: &mut Reply) -> bool {
    let response = match (name, args) {
        ("upgrade.isReady", []) | ("upgrade.keyscanner.isConnected", [0 | 1]) => "false ",
        // Stock negates a validity flag initialised to false. No probe means unknown here.
        ("upgrade.keyscanner.isBootloader", [0 | 1]) => "",
        ("upgrade.keyscanner.isReady" | "upgrade.keyscanner.getInfo", []) => "",
        (
            "upgrade.keyscanner.validate"
            | "upgrade.keyscanner.finish"
            | "upgrade.keyscanner.sendStart",
            [],
        ) => "false ",
        ("upgrade.start" | "upgrade.end" | "upgrade.neuron", [])
        | ("upgrade.keyscanner.begin", [0 | 1]) => "",
        _ => return false,
    };
    out.write_str(response).unwrap();
    true
}
