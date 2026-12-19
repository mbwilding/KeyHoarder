//! Isolated five page volume for offline replay. Offsets are relative to the volume.
use super::{Controller, Error, Journal, Operation, Progress, Runtime, SIZE, WORD, pending::PAGE};
use crate::focus::Focus;
use crate::focus::image::writer::{Completion, Failure, Input, TIMEOUT_MS};
use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    mem::MaybeUninit,
    pin::pin,
    task::{Context, Poll},
};
use embedded_storage_async::nor_flash::NorFlash;

pub mod ram;
#[cfg(test)]
mod tests;

const MARKER: usize = 2 * SIZE;
pub const CAPACITY: usize = MARKER + PAGE;

#[derive(Debug, PartialEq, Eq)]
pub enum MountError<E> {
    Geometry,
    Reserved,
    Image(Error),
    Read(E),
}

pub struct Volume<'a, N> {
    media: N,
    controller: Controller<'a>,
    request: Option<(u64, u32)>,
    fault: Option<Failure>,
}

impl<'a, N: NorFlash> Volume<'a, N> {
    pub async fn open(
        mut media: N,
        runtime: &'a mut Runtime,
        slot: &'a mut MaybeUninit<Journal>,
    ) -> Result<(&'a mut Focus, Self), MountError<N::Error>> {
        if media.capacity() != CAPACITY
            || N::ERASE_SIZE != PAGE
            || N::WRITE_SIZE != WORD
            || !matches!(N::READ_SIZE, 1 | 2 | 4)
        {
            return Err(MountError::Geometry);
        }
        let journal = slot.write(Journal::erased());
        media
            .read(MARKER as u32, &mut journal.marker)
            .await
            .map_err(MountError::Read)?;
        Journal::select(&journal.primary, &journal.staged, journal.marker)
            .map_err(MountError::Image)?;
        let mut buf = [0; 256];
        for start in (MARKER + WORD..CAPACITY).step_by(buf.len()) {
            let len = buf.len().min(CAPACITY - start);
            media
                .read(start as u32, &mut buf[..len])
                .await
                .map_err(MountError::Read)?;
            if buf[..len].iter().any(|&b| b != 255) {
                return Err(MountError::Reserved);
            }
        }
        media
            .read(0, &mut journal.primary)
            .await
            .map_err(MountError::Read)?;
        media
            .read(SIZE as u32, &mut journal.staged)
            .await
            .map_err(MountError::Read)?;
        let (focus, controller) = runtime.open(journal).map_err(MountError::Image)?;
        Ok((
            focus,
            Self {
                media,
                controller,
                request: None,
                fault: None,
            },
        ))
    }

    pub fn request_reset(&mut self) {
        self.controller.request_reset();
    }

    pub fn poll(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        if let Some(fault) = self.fault {
            return Progress::Fault(fault);
        }
        let step = self.controller.poll_transaction(input, now);
        match step {
            Progress::Submitted(ticket) => self.request = Some((ticket, now)),
            Progress::Fault(fault) => self.fault = Some(fault),
            _ => (),
        }
        step
    }

    /// A cancelled or failed transfer requires a fresh mount before another request.
    pub async fn service(&mut self, ticket: u64, now: impl Fn() -> u32) -> Result<(), Failure> {
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        let Some((id, start)) = self.request else {
            return Err(Failure::Rejected);
        };
        if id != ticket {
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
        let result = self.execute(ticket, active).await;
        if let Err(fault) = result {
            self.fault = Some(fault);
            return Err(fault);
        }
        if !self.controller.complete(now(), ticket, Completion::Success) {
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
        let base = if self.controller.journal().recovering() {
            0
        } else {
            SIZE
        };
        let operation = self
            .controller
            .pending(ticket)
            .ok_or(Failure::Rejected)?
            .operation();
        let media = &mut self.media;
        let mut check = [0; 256];
        if !matches!(operation, Operation::Program { .. }) {
            active()?;
            media
                .read(MARKER as u32, &mut check[..WORD])
                .await
                .map_err(|_| Failure::Callback)?;
            if check[..WORD] != self.controller.journal().marker {
                return Err(Failure::WriteMismatch);
            }
        }
        if matches!(operation, Operation::Publish | Operation::Retire) {
            let journal = self.controller.journal();
            let expected = if base == SIZE {
                &journal.staged
            } else {
                &journal.primary
            };
            for (i, chunk) in expected.chunks_exact(check.len()).enumerate() {
                active()?;
                media
                    .read((base + i * check.len()) as u32, &mut check)
                    .await
                    .map_err(|_| Failure::Callback)?;
                if check != chunk {
                    return Err(Failure::WriteMismatch);
                }
            }
        }
        let mut pending = self.controller.pending(ticket).ok_or(Failure::Rejected)?;
        let (offset, len, erase) = match operation {
            Operation::Erase => (base, SIZE, true),
            Operation::Program { offset } => (base + offset, pending.source.len(), false),
            Operation::Publish => (MARKER, WORD, false),
            Operation::Retire => (MARKER, PAGE, true),
        };
        active()?;
        if erase {
            media
                .erase(offset as u32, (offset + len) as u32)
                .await
                .map_err(|_| Failure::Callback)?;
        } else {
            media
                .write(offset as u32, pending.source)
                .await
                .map_err(|_| Failure::Callback)?;
        }
        for i in (0..len).step_by(check.len()) {
            active()?;
            let n = check.len().min(len - i);
            media
                .read((offset + i) as u32, &mut check[..n])
                .await
                .map_err(|_| Failure::Callback)?;
            if erase {
                if check[..n].iter().any(|&b| b != 255) {
                    return Err(Failure::EraseMismatch);
                }
            } else if check[..n] != pending.source[i..i + n] {
                return Err(Failure::WriteMismatch);
            }
        }
        active()?;
        assert!(pending.apply(0..pending.units()));
        Ok(())
    }
}

pub type Pump<'a> = dyn Fn(&mut Input<'_>, &mut Context<'_>) -> Progress + 'a;

impl<N: NorFlash> Volume<'_, N> {
    /// Poll once per USB turn. The caller schedules timer wakes for Wait.
    pub async fn drive<T>(self, now: impl Fn() -> u32, run: impl AsyncFnOnce(&Pump<'_>) -> T) -> T {
        let slot = Cell::new(Some(self));
        let request = Cell::new(None);
        let started = Cell::new(None);
        let fault = Cell::new(None);
        let worker = pin!(async {
            loop {
                let ticket = poll_fn(|_| match request.take() {
                    Some(ticket) => Poll::Ready(ticket),
                    None => Poll::Pending,
                })
                .await;
                let mut volume = slot.take().unwrap();
                if let Err(error) = volume.service(ticket, &now).await {
                    fault.set(Some(error));
                }
                slot.set(Some(volume));
            }
        });
        let worker = RefCell::new(worker);
        let pump = |input: &mut Input<'_>, cx: &mut Context<'_>| {
            if let Some(error) = fault.get() {
                return Progress::Fault(error);
            }
            let time = now();
            if let Some(start) = started.get() {
                let elapsed = time.wrapping_sub(start);
                if elapsed >= TIMEOUT_MS {
                    fault.set(Some(Failure::Timeout));
                    return Progress::Fault(Failure::Timeout);
                }
                assert!(worker.borrow_mut().as_mut().poll(cx).is_pending());
                let Some(volume) = slot.take() else {
                    return Progress::Wait(TIMEOUT_MS - elapsed);
                };
                slot.set(Some(volume));
                started.set(None);
                if let Some(error) = fault.get() {
                    return Progress::Fault(error);
                }
            }
            let mut volume = slot.take().unwrap();
            let time = now();
            let step = volume.poll(input, time);
            slot.set(Some(volume));
            if let Progress::Submitted(ticket) = step {
                request.set(Some(ticket));
                started.set(Some(time));
                cx.waker().wake_by_ref();
            }
            step
        };
        run(&pump).await
    }
}
