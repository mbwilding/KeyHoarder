use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use sha2::{Digest, Sha256};

const LOADER: u32 = 0x77000;
const END: u32 = 0x7df54;
const PARAMETERS: u32 = 0x7e000;
const SETTINGS: u32 = 0x7f000;
const SIZE: u32 = 0x80000;
const DIGEST: [u8; 32] = [
    0xa7, 0xde, 0xab, 0x65, 0x40, 0x0d, 0xf5, 0x2c, 0x63, 0x80, 0x4c, 0x6c, 0xe1, 0xb6, 0x4e, 0xbf,
    0x8c, 0x2d, 0xa6, 0x02, 0xff, 0xf8, 0x04, 0x9a, 0xb2, 0xfb, 0xbe, 0x33, 0x42, 0x93, 0x04, 0x96,
];

const fn record(request: bool) -> [u8; 16] {
    let mut data = [0; 16];
    data[0] = 1;
    data[4] = 16;
    data[12] = request as u8;
    let mut crc = u32::MAX;
    let mut i = 0;
    while i < 16 {
        crc ^= data[i] as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { 0xedb88320 } else { 0 };
            bit += 1;
        }
        i += 1;
    }
    let checksum = (!crc).to_le_bytes();
    let mut i = 0;
    while i < 4 {
        data[8 + i] = checksum[i];
        i += 1;
    }
    data
}

const BLANK: [u8; 16] = [0xff; 16];
const IDLE: [u8; 16] = record(false);
const REQUEST: [u8; 16] = record(true);

fn address(mbr: u32, uicr: u32, expected: u32) -> bool {
    match (mbr, uicr) {
        (u32::MAX, addr) | (addr, u32::MAX) => addr == expected,
        _ => mbr == expected && uicr == expected,
    }
}

fn recognised(flash: &mut impl ReadNorFlash, uicr: [u32; 2], digest: [u8; 32]) -> bool {
    let mut base = [0; 4];
    let mut params = [0; 4];
    if flash.capacity() != SIZE as usize
        || flash.read(0xff8, &mut base).is_err()
        || flash.read(0xffc, &mut params).is_err()
        || !address(u32::from_le_bytes(base), uicr[0], LOADER)
        || !address(u32::from_le_bytes(params), uicr[1], PARAMETERS)
    {
        return false;
    }
    let mut hash = Sha256::new();
    let mut buf = [0; 256];
    for offset in (LOADER..END).step_by(buf.len()) {
        let len = buf.len().min((END - offset) as usize);
        if flash.read(offset, &mut buf[..len]).is_err() {
            return false;
        }
        hash.update(&buf[..len]);
    }
    <[u8; 32]>::from(hash.finalize()) == digest
}

fn settings(flash: &mut impl ReadNorFlash) -> Option<[u8; 16]> {
    let mut header = [0; 16];
    flash.read(SETTINGS, &mut header).ok()?;
    let mut block = [0; 48];
    for offset in (SETTINGS + 16..SIZE).step_by(block.len()) {
        flash.read(offset, &mut block).ok()?;
        if block != [0xff; 48] {
            return None;
        }
    }
    Some(header)
}

pub(crate) struct N2<F>(F);

impl<F: NorFlash> N2<F> {
    #[cfg(all(feature = "first-save", target_arch = "arm"))]
    pub(crate) fn flash(&mut self) -> &mut F {
        &mut self.0
    }
    pub(crate) fn probe(mut flash: F, uicr: [u32; 2]) -> Option<Self> {
        if F::ERASE_SIZE != 4096
            || F::WRITE_SIZE != 4
            || !recognised(&mut flash, uicr, DIGEST)
            || !matches!(settings(&mut flash)?, IDLE | BLANK)
        {
            return None;
        }
        Some(Self(flash))
    }

    pub(crate) fn request(&mut self) -> bool {
        let Some(header) = settings(&mut self.0) else {
            return false;
        };
        if header == IDLE {
            if self.0.erase(SETTINGS, SIZE).is_err() {
                return false;
            }
        } else if header != BLANK {
            return false;
        }
        self.0.write(SETTINGS, &REQUEST).is_ok() && settings(&mut self.0) == Some(REQUEST)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use embedded_storage::nor_flash::{ErrorType, NorFlashErrorKind};

    struct Flash {
        code: std::vec::Vec<u8>,
        mbr: [u32; 2],
        page: [u8; 4096],
        erases: usize,
        writes: usize,
        corrupt: bool,
    }

    impl Default for Flash {
        fn default() -> Self {
            Self {
                code: std::vec::Vec::new(),
                mbr: [LOADER, PARAMETERS],
                page: [0xff; 4096],
                erases: 0,
                writes: 0,
                corrupt: false,
            }
        }
    }

    impl ErrorType for Flash {
        type Error = NorFlashErrorKind;
    }

    impl ReadNorFlash for Flash {
        const READ_SIZE: usize = 1;

        fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
            match offset {
                0xff8 => bytes.copy_from_slice(&self.mbr[0].to_le_bytes()),
                0xffc => bytes.copy_from_slice(&self.mbr[1].to_le_bytes()),
                LOADER..END if self.code.is_empty() => bytes.fill(0x23),
                LOADER..END => {
                    let i = (offset - LOADER) as usize;
                    bytes.copy_from_slice(&self.code[i..i + bytes.len()]);
                }
                SETTINGS..SIZE => {
                    let i = (offset - SETTINGS) as usize;
                    bytes.copy_from_slice(&self.page[i..i + bytes.len()]);
                }
                _ => return Err(NorFlashErrorKind::OutOfBounds),
            }
            Ok(())
        }

        fn capacity(&self) -> usize {
            SIZE as usize
        }
    }

    impl NorFlash for Flash {
        const WRITE_SIZE: usize = 4;
        const ERASE_SIZE: usize = 4096;

        fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
            assert_eq!((from, to), (SETTINGS, SIZE));
            self.page.fill(0xff);
            self.erases += 1;
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
            assert_eq!(offset, SETTINGS);
            assert_eq!(bytes, REQUEST);
            assert_eq!(self.page, [0xff; 4096]);
            self.page[..16].copy_from_slice(bytes);
            self.page[8] ^= u8::from(self.corrupt);
            self.writes += 1;
            Ok(())
        }
    }

    #[test]
    #[ignore = "requires the pinned historical image from tools/trial/loader.sh"]
    fn capture_historical_request() {
        let dir = std::path::PathBuf::from(std::env::var_os("TRIAL_DIR").unwrap());
        let mut flash = Flash {
            code: std::fs::read(dir.join("n2.bin")).unwrap(),
            ..Flash::default()
        };
        flash.page[..16].copy_from_slice(&IDLE);
        let mut n2 = N2::probe(flash, [LOADER, PARAMETERS]).unwrap();
        assert!(n2.request());
        assert_eq!((n2.0.erases, n2.0.writes), (1, 1));
        std::fs::write(dir.join("request.bin"), n2.0.page).unwrap();
    }

    #[test]
    fn probe_requires_known_code_and_consistent_mbr_or_uicr() {
        let uicr = [LOADER, PARAMETERS];
        let digest = Sha256::digest([0x23; (END - LOADER) as usize]).into();
        let mut flash = Flash::default();
        assert!(recognised(&mut flash, uicr, digest));
        assert!(recognised(&mut flash, [u32::MAX; 2], digest));
        assert!(!recognised(&mut flash, [0x75000, PARAMETERS], digest));
        flash.mbr = [u32::MAX; 2];
        assert!(recognised(&mut flash, uicr, digest));
        assert!(!recognised(&mut flash, [u32::MAX; 2], digest));
        flash.mbr = [LOADER, SETTINGS];
        assert!(!recognised(&mut flash, uicr, digest));
        flash.mbr = [0x75000, PARAMETERS];
        assert!(!recognised(&mut flash, uicr, digest));
        assert!(N2::probe(Flash::default(), uicr).is_none());
    }

    #[test]
    fn writes_a_verified_request_in_the_final_page_only() {
        assert_eq!(IDLE[8..12], 0x4ecb3738_u32.to_le_bytes());
        assert_eq!(REQUEST[8..12], 0xf677505d_u32.to_le_bytes());
        for (before, erases) in [(IDLE, 1), (BLANK, 0)] {
            let mut n2 = N2(Flash::default());
            n2.0.page[..16].copy_from_slice(&before);
            assert!(n2.request());
            assert!(!n2.request());
            assert_eq!((n2.0.erases, n2.0.writes), (erases, 1));
        }
    }

    #[test]
    fn rejects_foreign_data_and_failed_readback() {
        for i in [0, 8, 12, 16, 4095] {
            let mut n2 = N2(Flash::default());
            n2.0.page[..16].copy_from_slice(&IDLE);
            n2.0.page[i] ^= 1;
            assert!(!n2.request());
            assert_eq!((n2.0.erases, n2.0.writes), (0, 0));
        }
        let mut n2 = N2(Flash {
            corrupt: true,
            ..Flash::default()
        });
        assert!(!n2.request());
    }
}
