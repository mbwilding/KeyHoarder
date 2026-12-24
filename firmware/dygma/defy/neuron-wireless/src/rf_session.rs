use crate::{
    Events,
    connection::{
        Action, Selector, Signals,
        rf::{Pair, Pipe, Release},
    },
};
use core::pin::Pin;
use dygma_device::defy::trial::{Stage, rf_typing};
use dygma_protocol::Side;
use embassy_futures::select::{Either, select};

pub type Outcome = Result<u32, (Stage, u32, u32)>;

pub trait Gateway {
    type Shutdown;
    fn exchange(&mut self, pair: &mut Pair) -> [Result<(), u32>; 2];
    fn flush(&mut self, side: Side, pipe: &mut Pipe) -> Result<(), u32>;
    fn stop(self) -> Result<Self::Shutdown, u32>;
    fn poll_stop(stopping: &mut Self::Shutdown);
}

pub async fn start_when_ready<G: Gateway, D: Future<Output = ()>>(
    events: &Events,
    ready: impl Fn() -> bool,
    start: impl FnOnce() -> Result<G, (Stage, u32, u32)>,
    now_us: impl Fn() -> u64,
    inputs: impl Fn() -> (bool, [bool; 2]),
    delay: impl Fn() -> D,
    mut io: Pin<&mut impl Future>,
) -> Outcome {
    use core::task::Poll;
    let done = core::future::poll_fn(|cx| {
        if io.as_mut().poll(cx).is_ready() {
            Poll::Ready(true)
        } else if ready() {
            Poll::Ready(false)
        } else {
            Poll::Pending
        }
    })
    .await;
    if done {
        return Ok(0);
    }
    serve::<false, _, _>(events, start()?, now_us, inputs, delay, io).await
}

pub async fn serve<const TIMED: bool, G: Gateway, D: Future<Output = ()>>(
    events: &Events,
    mut radio: G,
    now_us: impl Fn() -> u64,
    inputs: impl Fn() -> (bool, [bool; 2]),
    delay: impl Fn() -> D,
    mut io: Pin<&mut impl Future>,
) -> Outcome {
    let mut pair = Pair::new(Release::LatchedLoss);
    let mut selector = Selector::new(false);
    let mut reports = [0u16; 2];
    let drive = async {
        let start = now_us();
        let mut last_good = [start as u32; 2];
        loop {
            let now = now_us();
            let (vbus, connectors) = inputs();
            events.sample_vbus(vbus);
            if !vbus {
                return Err((Stage::STOP, 1, 0));
            }
            if TIMED && now.wrapping_sub(start) >= 10_000_000 {
                break;
            }
            let sides = [Side::Left, Side::Right];
            let links = radio.exchange(&mut pair);
            for (i, result) in links.iter().enumerate() {
                if !TIMED && *result == Err(1) {
                    // Both gateway queues can be busy while the radio links stay up.
                    if (now as u32).wrapping_sub(last_good[i]) >= 32_000 {
                        pair.pipe(sides[i]).set_online(false);
                    }
                } else {
                    last_good[i] = now as u32;
                }
            }
            let turn = pair.step(
                events,
                &mut selector,
                now,
                Signals {
                    rf_started: true,
                    wireless_board: true,
                    usb_ready: events.online(),
                    vbus: Some(vbus),
                    connectors,
                    ..Default::default()
                },
            );
            if matches!(
                turn.effects.action,
                Some(Action::Reset | Action::StartBleAndClearForce)
            ) {
                return Err((Stage::STOP, 2, 0));
            }
            pair.drain_telemetry(events, 15);
            let lighting = pair.poll_lighting(events);
            for (i, link) in links.into_iter().enumerate() {
                if !TIMED && link == Err(1) {
                    continue;
                }
                link.map_err(|error| (Stage::RECEIVE, error, i as u32))?;
                let command = turn.callbacks[i].map_err(|_| (Stage::RECEIVE, 0, i as u32))?;
                if lighting[i].is_some() {
                    let side = sides[i];
                    let pipe = pair.pipe(side);
                    match radio.flush(side, pipe) {
                        Err(1) if !TIMED => (),
                        Err(error) => return Err((Stage::RECEIVE, error, i as u32)),
                        Ok(()) => (),
                    }
                }
                if TIMED && command == Some(dygma_protocol::HAS_KEYS) {
                    reports[i] = reports[i].saturating_add(1);
                }
            }
            delay().await;
        }
        let detail = rf_typing::encode(reports);
        if !events.online() || reports == [0; 2] {
            return Err((Stage::CONNECT, 1, detail));
        }
        Ok(detail)
    };
    let result = select(drive, io.as_mut()).await;
    pair.disconnect(events, (now_us() / 1000) as u32);
    let mut stopping = radio.stop();
    let drain = async {
        for _ in 0..50 {
            if let Ok(state) = &mut stopping {
                G::poll_stop(state);
            }
            delay().await;
        }
    };
    let Either::First(outcome) = result else {
        drain.await;
        return if TIMED {
            Err((Stage::HID, 1, 0))
        } else {
            stopping.map_err(|e| (Stage::STOP, e, 0)).map(|_| 0)
        };
    };
    match select(drain, io).await {
        Either::First(()) => stopping.map_err(|e| (Stage::STOP, e, 0)).and(outcome),
        Either::Second(_) => Err((Stage::HID, 1, 0)),
    }
}
