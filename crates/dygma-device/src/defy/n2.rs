//! The 16 byte request record the historical N2 loader reads from the last flash page.

use crate::crc32;

/// SHA256 of the historical N2 code at `LOADER..LOADER_END`.
pub const LOADER_DIGEST: [u8; 32] = [
    0xa7, 0xde, 0xab, 0x65, 0x40, 0x0d, 0xf5, 0x2c, 0x63, 0x80, 0x4c, 0x6c, 0xe1, 0xb6, 0x4e, 0xbf,
    0x8c, 0x2d, 0xa6, 0x02, 0xff, 0xf8, 0x04, 0x9a, 0xb2, 0xfb, 0xbe, 0x33, 0x42, 0x93, 0x04, 0x96,
];

pub const fn record(request: bool) -> [u8; 16] {
    let mut data = [0; 16];
    data[0] = 1;
    data[4] = 16;
    data[12] = request as u8;
    let checksum = crc32(&data).to_le_bytes();
    let mut i = 0;
    while i < 4 {
        data[8 + i] = checksum[i];
        i += 1;
    }
    data
}

pub const BLANK: [u8; 16] = [0xff; 16];
pub const IDLE: [u8; 16] = record(false);
pub const REQUEST: [u8; 16] = record(true);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_carry_the_published_checksums() {
        assert_eq!(IDLE[8..12], 0x4ecb_3738u32.to_le_bytes());
        assert_eq!(REQUEST[8..12], 0xf677_505du32.to_le_bytes());
    }
}
