use super::Reply;
use core::fmt::Write;

pub(super) const HEADER: u16 = 4;
pub(super) const SLICES: [u16; 16] = [
    80, 1548, 1, 16, 10, 1, 1, 234, 1, 5, 1600, 64, 890, 5, 14, 2048,
];
const APPENDED: u16 = 326 + 4 + 4;
const UNSEALED: u16 = 0;

pub(super) const fn layout() -> (u16, u16) {
    let mut used = HEADER;
    let mut crc = 0u16;
    let mut i = 0;
    while i < SLICES.len() {
        used += SLICES[i];
        crc ^= SLICES[i];
        let mut bit = 0;
        while bit < 16 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xa001 } else { 0 };
            bit += 1;
        }
        i += 1;
    }
    (used + APPENDED, crc)
}

pub(super) fn handles(name: &str) -> bool {
    matches!(name, "settings.crc" | "eeprom.contents" | "eeprom.free")
}

pub(super) fn command(name: &str, args: &[u16], out: &mut Reply) -> bool {
    const LAYOUT: (u16, u16) = layout();
    let (used, crc) = LAYOUT;
    match (name, args) {
        ("settings.crc", []) => write!(out, "{crc}/{UNSEALED}").unwrap(),
        ("eeprom.free", []) => {
            out.write_char('-').unwrap();
            out.number(used);
        }
        ("eeprom.contents", _) => {}
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::{END, Focus};

    fn query<'a>(focus: &'a mut Focus, command: &str) -> &'a [u8] {
        for byte in command.bytes() {
            assert!(focus.push(byte).is_none());
        }
        focus.push(b'\n').unwrap()
    }

    #[test]
    fn allocation_and_crc_match_the_released_slice_order() {
        assert_eq!(layout(), (6856, 7418));
        let mut f = Focus::default();
        assert_eq!(query(&mut f, "eeprom.free"), b"-6856 \r\n.\r\n");
        assert_eq!(query(&mut f, "settings.crc"), b"7418/0\r\n.\r\n");
        assert_eq!(query(&mut f, "settings.valid?"), b"false \r\n.\r\n");
    }

    #[test]
    fn zero_length_eeprom_cannot_read_or_overwrite_volatile_settings() {
        let mut f = Focus::default();
        assert_eq!(query(&mut f, "settings.defaultLayer 3"), END);
        assert_eq!(query(&mut f, "eeprom.contents"), END);
        assert_eq!(query(&mut f, "eeprom.contents 0 1 250 28"), END);
        assert_eq!(query(&mut f, "settings.defaultLayer"), b"3 \r\n.\r\n");
        assert_eq!(query(&mut f, "settings.crc"), b"7418/0\r\n.\r\n");
        assert_eq!(query(&mut f, "settings.valid?"), b"false \r\n.\r\n");
    }
}
