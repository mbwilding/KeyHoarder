const VERSION: &[u8] =
    concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes();
const FIRMWARE: &[u8] =
    concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype \r\n.\r\n").as_bytes();
const HELP: &[u8] = b"version\r\nhardware.version\nhardware.firmware\r\nhelp\r\n\r\n.\r\n";
const EMPTY: &[u8] = b"\r\n.\r\n";

#[derive(Default)]
pub struct Focus {
    line: [u8; 32],
    len: usize,
}

impl Focus {
    /// Feed CDC bytes in order. Discard partial lines on disconnect by resetting to default.
    pub fn push(&mut self, byte: u8) -> Option<&'static [u8]> {
        if byte != b'\n' {
            if let Some(dst) = self.line.get_mut(self.len) {
                *dst = byte;
            }
            self.len = self.len.saturating_add(1);
            return None;
        }

        let len = core::mem::take(&mut self.len);
        let line = self.line.get(..len).unwrap_or_default();
        Some(match line.strip_suffix(b"\r").unwrap_or(line) {
            b"version" => VERSION,
            b"hardware.version" => b"Defy-wireless \r\n.\r\n",
            b"hardware.firmware" => FIRMWARE,
            b"help" => HELP,
            _ => EMPTY,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_queries_and_multiple_lines_preserve_framing() {
        let mut focus = Focus::default();
        for &byte in b"hardware.ver" {
            assert_eq!(focus.push(byte), None);
        }
        let mut replies = b"sion\r\nversion\nhardware.firmware\n"
            .iter()
            .filter_map(|&byte| focus.push(byte));
        assert_eq!(replies.next().unwrap(), b"Defy-wireless \r\n.\r\n");
        assert_eq!(
            replies.next().unwrap(),
            concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype\r\n.\r\n").as_bytes()
        );
        assert_eq!(
            replies.next().unwrap(),
            concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype \r\n.\r\n").as_bytes()
        );
        assert_eq!(replies.next(), None);
    }

    #[test]
    fn rejects_unsupported_commands_arguments_and_embedded_nulls() {
        let mut focus = Focus::default();
        for line in [
            "upgrade.neuron",
            "hardware.side_power 0",
            "version 1",
            "help\0",
            "",
        ] {
            for byte in line.bytes() {
                assert_eq!(focus.push(byte), None);
            }
            assert_eq!(focus.push(b'\n').unwrap(), b"\r\n.\r\n");
        }
    }

    #[test]
    fn overflow_discards_the_entire_line_then_help_lists_only_supported_queries() {
        let mut focus = Focus::default();
        for _ in 0..256 {
            assert_eq!(focus.push(b'x'), None);
        }
        let mut replies = b"version\nhelp\n"
            .iter()
            .filter_map(|&byte| focus.push(byte));
        assert_eq!(replies.next(), Some(EMPTY));
        assert_eq!(
            replies.next().unwrap(),
            b"version\r\nhardware.version\nhardware.firmware\r\nhelp\r\n\r\n.\r\n"
        );
        assert_eq!(replies.next(), None);
    }
}
