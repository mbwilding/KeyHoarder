use super::*;
use embedded_storage_async::nor_flash::{ErrorType, NorFlashErrorKind};

#[derive(Clone)]
pub struct Flash {
    pub(super) bytes: [u8; 3 * PAGE as usize],
    pub(super) left: usize,
}

impl Flash {
    pub fn new() -> Self {
        Self {
            bytes: [0xff; 3 * PAGE as usize],
            left: usize::MAX,
        }
    }

    pub(super) fn at(address: u32, len: usize) -> usize {
        assert!(address >= BONDS.start && address + len as u32 <= BONDS.end);
        (address - BONDS.start) as usize
    }

    fn spend(&mut self) -> Result<(), NorFlashErrorKind> {
        self.left = self.left.checked_sub(1).ok_or(NorFlashErrorKind::Other)?;
        Ok(())
    }
}

impl ErrorType for Flash {
    type Error = NorFlashErrorKind;
}
impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;
    async fn read(&mut self, offset: u32, data: &mut [u8]) -> Result<(), Self::Error> {
        let p = Self::at(offset, data.len());
        data.copy_from_slice(&self.bytes[p..p + data.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        BONDS.end as usize
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE as usize;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        assert_eq!(from % PAGE, 0);
        assert_eq!(to - from, PAGE);
        let p = Self::at(from, Self::ERASE_SIZE);
        self.bytes[p..p + 128].fill(0xff);
        self.spend()?;
        self.bytes[p..p + Self::ERASE_SIZE].fill(0xff);
        Ok(())
    }

    async fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), Self::Error> {
        assert_eq!(offset % 4, 0);
        assert!(data.len().is_multiple_of(4));
        let p = Self::at(offset, data.len());
        for (i, word) in data.as_chunks::<4>().0.iter().enumerate() {
            let at = p + 4 * i;
            self.bytes[at] &= word[0];
            self.spend()?;
            self.bytes[at..at + 4].copy_from_slice(word);
        }
        Ok(())
    }
}

impl Default for Flash {
    fn default() -> Self {
        Self::new()
    }
}
