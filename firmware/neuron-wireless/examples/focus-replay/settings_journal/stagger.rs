use super::*;
use embedded_storage_async::nor_flash::{ErrorType, NorFlash, ReadNorFlash};

pub(super) const ENABLED: bool = option_env!("DEFY_VOLUME_STAGGER").is_some();

#[derive(Clone, Copy)]
pub(super) enum Arrival {
    Paired,
    Before(bool),
    After(bool),
}

pub(super) struct Schedule {
    pub arrival: Arrival,
    pub pending: Cell<bool>,
}

impl Schedule {
    pub fn start(&self) {
        let reading = self.pending.get();
        match (reading, self.arrival) {
            (true, Arrival::Before(reverse) | Arrival::After(reverse)) => {
                inject();
                pend(reverse);
            }
            _ => arrive(),
        }
    }

    pub fn end(&self) {
        read_grant();
        if let Arrival::After(reverse) = self.arrival {
            late(reverse);
        }
    }
}

#[inline(always)]
fn pend(two: bool) {
    if two {
        interrupt::GPIOTE.pend()
    } else {
        interrupt::TWISPI1.pend()
    }
}

#[inline(always)]
fn late(reverse: bool) {
    volume_late();
    pend(!reverse);
}

pub(super) struct Media<'a> {
    pub ram: &'a mut Ram,
    pub schedule: &'a Schedule,
}

impl ErrorType for Media<'_> {
    type Error = <Ram as ErrorType>::Error;
}

impl ReadNorFlash for Media<'_> {
    const READ_SIZE: usize = Ram::READ_SIZE;
    fn capacity(&self) -> usize {
        self.ram.capacity()
    }
    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        let verify = bytes.len() != image::SIZE;
        if verify {
            self.schedule.pending.set(true);
        }
        self.ram.read(offset, bytes).await?;
        if verify {
            self.schedule.pending.set(false);
            read_data();
            if let Arrival::Before(reverse) = self.schedule.arrival {
                late(reverse);
            }
        }
        Ok(())
    }
}

impl NorFlash for Media<'_> {
    const WRITE_SIZE: usize = Ram::WRITE_SIZE;
    const ERASE_SIZE: usize = Ram::ERASE_SIZE;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        self.ram.erase(from, to).await
    }
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        self.ram.write(offset, bytes).await
    }
}
