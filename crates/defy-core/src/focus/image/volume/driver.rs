use super::{Failure, Input, Progress, TIMEOUT_MS};
use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::pin,
    task::{Context, Poll},
};
pub(crate) trait Storage {
    fn poll(&mut self, input: &mut Input<'_>, now: u32) -> Progress;
    async fn service(&mut self, ticket: u64, now: impl Fn() -> u32) -> Result<(), Failure>;
}

pub type Pump<'a> = dyn Fn(&mut Input<'_>, &mut Context<'_>) -> Progress + 'a;

pub(crate) async fn drive<T>(
    storage: impl Storage,
    now: impl Fn() -> u32,
    run: impl AsyncFnOnce(&Pump<'_>) -> T,
) -> T {
    let slot = Cell::new(Some(storage));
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
