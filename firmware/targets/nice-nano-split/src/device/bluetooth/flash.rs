use super::{BASE, Bonds, output, svc};
use core::{
    ptr,
    sync::atomic::{AtomicU8, Ordering},
};
use embassy_time::{Duration, Timer, with_timeout};
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashErrorKind as Error, ReadNorFlash,
};

use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};

static LOCK: Mutex<CriticalSectionRawMutex, ()> = Mutex::new(());

pub(super) struct Flash {
    start: u32,
    end: u32,
}

impl Flash {
    pub(super) fn settings() -> Self {
        Self {
            start: super::super::left::SETTINGS.base,
            end: BASE,
        }
    }
    pub(super) fn bonds() -> Self {
        Self {
            start: BASE,
            end: Bonds::END,
        }
    }
    fn permits(&self, at: u32, len: usize) -> bool {
        at >= self.start
            && at
                .checked_add(len as u32)
                .is_some_and(|end| end <= self.end)
    }
}

static STATE: AtomicU8 = AtomicU8::new(0);
static mut BUFFER: [u32; 64] = [0; 64];

pub(super) fn active() -> bool {
    STATE.load(Ordering::Acquire) == 1
}

pub(super) fn complete(ok: bool) {
    if active() {
        STATE.store(if ok { 2 } else { 3 }, Ordering::Release);
    }
}

pub(super) async fn finish() {
    let _ = with_timeout(Duration::from_secs(2), drain()).await;
}

async fn drain() {
    while active() {
        let mut event = 0u32;
        if svc::<0x4b>(output(&mut event), 0, 0, 0).is_ok() && matches!(event, 2 | 3) {
            complete(event == 2);
        } else {
            Timer::after_millis(1).await;
        }
    }
}

async fn operation<const ID: u8>(at: u32, src: u32, words: u32) -> Result<(), Error> {
    STATE.store(1, Ordering::Release);
    for _ in 0..50 {
        match svc::<ID>(at, src, words, 0) {
            Ok(()) => {
                while active() {
                    Timer::after_millis(1).await;
                }
                return (STATE.swap(0, Ordering::AcqRel) == 2)
                    .then_some(())
                    .ok_or(Error::Other);
            }
            Err(17) => Timer::after_millis(10).await,
            Err(_) => break,
        }
    }
    STATE.store(0, Ordering::Release);
    Err(Error::Other)
}

impl ErrorType for Flash {
    type Error = Error;
}
impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        self.end as usize
    }
    async fn read(&mut self, at: u32, out: &mut [u8]) -> Result<(), Error> {
        if !self.permits(at, out.len()) {
            return Err(Error::OutOfBounds);
        }
        unsafe { ptr::copy_nonoverlapping(at as *const u8, out.as_mut_ptr(), out.len()) };
        Ok(())
    }
}
impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        if from >= to
            || !(from | to).is_multiple_of(4096)
            || !self.permits(from, (to - from) as usize)
        {
            return Err(Error::OutOfBounds);
        }
        let _lock = LOCK.lock().await;
        if active() {
            return Err(Error::Other);
        }
        for page in from / 4096..to / 4096 {
            operation::<0x28>(page, 0, 0).await?;
        }
        Ok(())
    }
    async fn write(&mut self, at: u32, bytes: &[u8]) -> Result<(), Error> {
        let _lock = LOCK.lock().await;
        if !at.is_multiple_of(4)
            || !bytes.len().is_multiple_of(4)
            || !self.permits(at, bytes.len())
            || bytes.len() > 256
            || active()
        {
            return Err(Error::Other);
        }
        let buffer = (&raw mut BUFFER).cast::<u8>();
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len()) };
        operation::<0x29>(at, buffer as u32, bytes.len() as u32 / 4).await
    }
}
