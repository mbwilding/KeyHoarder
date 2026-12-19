use super::{PAGE, SIZE, WORD};
use core::{future::poll_fn, task::Poll};
use embedded_storage_async::nor_flash::{ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};

/// One disposable volume. Reuse only its bytes when simulating a power cut.
pub struct Memory<const N: usize>(pub [u8; N]);

impl<const N: usize> Memory<N> {
    pub fn seeded(primary: &[u8; SIZE]) -> Self {
        let mut media = Self([0xff; N]);
        media.0[..SIZE].copy_from_slice(primary);
        media
    }
}

impl<const N: usize> ErrorType for Memory<N> {
    type Error = NorFlashErrorKind;
}

async fn suspend() {
    let mut pending = true;
    poll_fn(|cx| {
        if core::mem::take(&mut pending) {
            cx.waker().wake_by_ref();
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await
}

impl<const N: usize> ReadNorFlash for Memory<N> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        self.0.len()
    }
    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        let src = self
            .0
            .get(offset as usize..)
            .and_then(|data| data.get(..bytes.len()))
            .ok_or(NorFlashErrorKind::OutOfBounds)?;
        bytes.copy_from_slice(src);
        suspend().await;
        Ok(())
    }
}

impl<const N: usize> NorFlash for Memory<N> {
    const WRITE_SIZE: usize = WORD;
    const ERASE_SIZE: usize = PAGE;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        if !(from as usize).is_multiple_of(PAGE) || !(to as usize).is_multiple_of(PAGE) {
            return Err(NorFlashErrorKind::NotAligned);
        }
        let data = self
            .0
            .get_mut(from as usize..to as usize)
            .ok_or(NorFlashErrorKind::OutOfBounds)?;
        for page in data.as_chunks_mut::<PAGE>().0 {
            page.fill(0xff);
            suspend().await;
        }
        Ok(())
    }
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        if !(offset as usize).is_multiple_of(WORD) || !bytes.len().is_multiple_of(WORD) {
            return Err(NorFlashErrorKind::NotAligned);
        }
        let dst = self
            .0
            .get_mut(offset as usize..)
            .and_then(|data| data.get_mut(..bytes.len()))
            .ok_or(NorFlashErrorKind::OutOfBounds)?;
        if dst.iter().any(|&b| b != 255) {
            return Err(NorFlashErrorKind::Other);
        }
        for (to, from) in dst
            .as_chunks_mut::<WORD>()
            .0
            .iter_mut()
            .zip(bytes.as_chunks::<WORD>().0)
        {
            to.copy_from_slice(from);
            suspend().await;
        }
        Ok(())
    }
}
