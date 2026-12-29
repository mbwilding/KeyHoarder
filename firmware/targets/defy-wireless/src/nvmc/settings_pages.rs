use dygma_device::diagnostic_wire::SettingsPages;
use embedded_storage::nor_flash::ReadNorFlash;

const MBR: u32 = 0xff8;
const PAGE: u32 = 4096;

#[cfg(target_arch = "arm")]
impl crate::Neuron<'_> {
    pub fn inspect_settings_pages(&mut self, flash: &mut embassy_nrf::nvmc::Nvmc<'_>) {
        self.settings_pages = scan(flash, embassy_nrf::pac::UICR.nrffw(0).read());
    }
}

fn scan(flash: &mut impl ReadNorFlash, uicr: u32) -> SettingsPages {
    let mut word = [0; 4];
    if flash.capacity() != 512 * 1024 || flash.read(MBR, &mut word).is_err() {
        return SettingsPages::ReadFailed;
    }
    let loader = u32::from_le_bytes(word);
    if !matches!(loader, 0x75000 | 0x77000) || (uicr != u32::MAX && uicr != loader) {
        return SettingsPages::Unknown;
    }
    let mut blank = [true; 2];
    let mut buf = [0; 128];
    for (index, erased) in blank.iter_mut().enumerate() {
        let start = loader - (2 - index as u32) * PAGE;
        for offset in (start..start + PAGE).step_by(buf.len()) {
            if flash.read(offset, &mut buf).is_err() {
                return SettingsPages::ReadFailed;
            }
            *erased &= buf == [0xff; 128];
        }
    }
    SettingsPages::Scanned { loader, blank }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_storage::nor_flash::{ErrorType, NorFlashErrorKind};

    struct Reader {
        loader: u32,
        reads: usize,
        fail: Option<usize>,
    }

    impl ErrorType for Reader {
        type Error = NorFlashErrorKind;
    }

    impl ReadNorFlash for Reader {
        const READ_SIZE: usize = 1;
        fn capacity(&self) -> usize {
            512 * 1024
        }
        fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
            let index = self.reads;
            self.reads += 1;
            if index == 0 {
                assert_eq!(offset, MBR);
                bytes.copy_from_slice(&self.loader.to_le_bytes());
            } else {
                assert_eq!(bytes.len(), 128);
                assert_eq!(offset, self.loader - 8192 + (index as u32 - 1) * 128);
                bytes.fill(255);
            }
            if self.fail == Some(index) {
                return Err(NorFlashErrorKind::Other);
            }
            Ok(())
        }
    }

    #[test]
    fn bounded_reads_never_return_a_partial_snapshot() {
        for loader in [0x75000, 0x77000] {
            for fail in (0..65).map(Some).chain([None]) {
                let mut reader = Reader {
                    loader,
                    reads: 0,
                    fail,
                };
                let status = scan(&mut reader, loader);
                if let Some(index) = fail {
                    assert_eq!(status, SettingsPages::ReadFailed);
                    assert_eq!(reader.reads, index + 1);
                } else {
                    assert_eq!(
                        status,
                        SettingsPages::Scanned {
                            loader,
                            blank: [true; 2]
                        }
                    );
                    assert_eq!(reader.reads, 65);
                }
            }
        }
    }

    #[test]
    fn unsupported_layout_never_reads_settings() {
        for (loader, uicr) in [
            (0x77000, 0x75000),
            (0x77000, 0),
            (0x77001, u32::MAX),
            (u32::MAX, 0x77000),
        ] {
            let mut reader = Reader {
                loader,
                reads: 0,
                fail: None,
            };
            assert_eq!(scan(&mut reader, uicr), SettingsPages::Unknown);
            assert_eq!(reader.reads, 1);
        }
    }
}
