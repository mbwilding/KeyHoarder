#![no_std]
#![forbid(unsafe_code)]

pub mod defy;
pub mod diagnostic_wire;

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < table.len() {
        let mut value = i as u32;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ if value & 1 != 0 { 0xedb8_8320 } else { 0 };
            bit += 1;
        }
        table[i] = value;
        i += 1;
    }
    table
};

/// Reflected IEEE CRC32 as used by the N2 loader, its request record and Nordic `dl_crc32`.
pub const fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    let mut i = 0;
    while i < data.len() {
        crc = (crc >> 8) ^ CRC_TABLE[((crc as u8) ^ data[i]) as usize];
        i += 1;
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
