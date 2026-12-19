//! Asynchronous storage for one stock EEPROM image. All offsets are volume relative.
pub use super::writer::Progress;
use super::{
    Error, Focus, SIZE,
    writer::{CHUNK, Completion, Failure, Input, Save, Step, TIMEOUT_MS, WriterStorage},
};
pub use driver::Pump;
use embedded_storage_async::nor_flash::NorFlash;

pub(super) mod driver;
mod provision;
pub use provision::{Provision, fingerprint, provision, read_profile};
pub mod ram;
#[cfg(test)]
mod tests;

#[inline(always)]
fn matches_readback(actual: &[u8], expected: &[u8]) -> bool {
    if option_env!("DEFY_VOLUME_BYTES").is_some() || actual.len() == WORD {
        actual == expected
    } else {
        super::writer::equal_blocks(actual, expected)
    }
}

pub const PAGE: usize = 4096;
const WORD: usize = 4;
pub type Ram = ram::Memory<SIZE>;

#[derive(Debug, PartialEq, Eq)]
pub enum MountError<E> {
    Geometry,
    Fingerprint,
    Image(Error),
    Read(E),
}

pub struct Runtime {
    storage: WriterStorage,
    pages: [u8; SIZE],
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            storage: WriterStorage::default(),
            pages: [0; SIZE],
        }
    }
}

pub struct Volume<'a, N> {
    media: N,
    pages: &'a mut [u8; SIZE],
    save: &'a mut Save,
    request: Option<(u64, u32)>,
    fault: Option<Failure>,
}

fn geometry<N: NorFlash>(media: &N) -> bool {
    media.capacity() == SIZE
        && N::ERASE_SIZE == PAGE
        && N::WRITE_SIZE == WORD
        && matches!(N::READ_SIZE, 1 | 2 | 4)
}

impl<'a, N: NorFlash> Volume<'a, N> {
    pub async fn open(
        mut media: N,
        runtime: &'a mut Runtime,
    ) -> Result<(&'a mut Focus, Self), MountError<N::Error>> {
        if !geometry(&media) {
            return Err(MountError::Geometry);
        }
        let pages = &mut runtime.pages;
        media.read(0, pages).await.map_err(MountError::Read)?;
        let (focus, save) = runtime.storage.open(pages).map_err(MountError::Image)?;
        Ok((
            focus,
            Self {
                media,
                pages,
                save,
                request: None,
                fault: None,
            },
        ))
    }

    pub fn request_reset(&mut self) {
        self.save.request_reset()
    }

    pub fn poll(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        if let Some(error) = self.fault {
            return Progress::Fault(error);
        }
        match self.save.poll_input(input, now, self.pages) {
            Step::Idle => Progress::Idle,
            Step::Progress => Progress::More,
            Step::Wait(ms) => Progress::Wait(ms),
            Step::ResetReady => Progress::ResetReady,
            Step::Fault(error) => {
                self.fault = Some(error);
                Progress::Fault(error)
            }
            Step::Erase { ticket } | Step::Program { ticket, .. } => {
                self.request = Some((ticket, now));
                Progress::Submitted(ticket)
            }
        }
    }

    /// Cancellation leaves the outcome unknown. Require a fresh mount on any failure.
    pub async fn service(&mut self, ticket: u64, now: impl Fn() -> u32) -> Result<(), Failure> {
        if let Some(error) = self.fault {
            return Err(error);
        }
        let Some((id, start)) = self.request else {
            return Err(Failure::Rejected);
        };
        if ticket != id {
            return Err(Failure::Rejected);
        }
        self.request = None;
        self.fault = Some(Failure::Callback);
        let active = || {
            if now().wrapping_sub(start) < TIMEOUT_MS {
                Ok(())
            } else {
                Err(Failure::Timeout)
            }
        };
        if let Err(error) = self.execute(ticket, active).await {
            self.fault = Some(error);
            return Err(error);
        }
        if !self.save.complete(now(), ticket, Completion::Success) {
            self.fault = Some(Failure::Timeout);
            return Err(Failure::Timeout);
        }
        self.fault = None;
        Ok(())
    }

    async fn execute(
        &mut self,
        ticket: u64,
        active: impl Fn() -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let transfer = self.save.active().ok_or(Failure::Rejected)?;
        let request = transfer.pending(ticket).ok_or(Failure::Rejected)?;
        active()?;
        match request {
            Step::Erase { .. } => {
                self.media
                    .erase(0, SIZE as u32)
                    .await
                    .map_err(|_| Failure::Callback)?;
                for (i, chunk) in self.pages.as_chunks_mut::<CHUNK>().0.iter_mut().enumerate() {
                    active()?;
                    self.media
                        .read((i * CHUNK) as u32, chunk)
                        .await
                        .map_err(|_| Failure::Callback)?;
                    if !matches_readback(chunk, &[255; CHUNK]) {
                        return Err(Failure::EraseMismatch);
                    }
                }
            }
            Step::Program { offset, bytes, .. } => {
                if offset == 0 {
                    verify(&mut self.media, self.pages, &active).await?;
                    active()?;
                }
                self.media
                    .write(offset as u32, bytes)
                    .await
                    .map_err(|_| Failure::Callback)?;
                let dest = &mut self.pages[offset..offset + bytes.len()];
                active()?;
                self.media
                    .read(offset as u32, dest)
                    .await
                    .map_err(|_| Failure::Callback)?;
                if !matches_readback(dest, bytes) {
                    return Err(Failure::WriteMismatch);
                }
                if offset == 0 {
                    verify(&mut self.media, self.pages, &active).await?;
                }
            }
            _ => return Err(Failure::Rejected),
        }
        active()
    }

    /// Pump once per USB turn and schedule timer wakes for Wait.
    pub async fn drive<T>(self, now: impl Fn() -> u32, run: impl AsyncFnOnce(&Pump<'_>) -> T) -> T {
        driver::drive(self, now, run).await
    }
}

async fn verify<N: NorFlash>(
    media: &mut N,
    pages: &[u8; SIZE],
    active: impl Fn() -> Result<(), Failure>,
) -> Result<(), Failure> {
    let mut check = [0; CHUNK];
    for (i, chunk) in pages.as_chunks::<CHUNK>().0.iter().enumerate() {
        active()?;
        media
            .read((i * CHUNK) as u32, &mut check)
            .await
            .map_err(|_| Failure::Callback)?;
        if !matches_readback(&check, chunk) {
            return Err(Failure::WriteMismatch);
        }
    }
    Ok(())
}

impl<N: NorFlash> driver::Storage for Volume<'_, N> {
    fn poll(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        self.poll(input, now)
    }
    async fn service(&mut self, ticket: u64, now: impl Fn() -> u32) -> Result<(), Failure> {
        self.service(ticket, now).await
    }
}
