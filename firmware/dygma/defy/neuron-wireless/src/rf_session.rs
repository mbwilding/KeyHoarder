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
            let links = radio.exchange(&mut pair);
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
                link.map_err(|error| (Stage::RECEIVE, error, i as u32))?;
                let command = turn.callbacks[i].map_err(|_| (Stage::RECEIVE, 0, i as u32))?;
                if lighting[i].is_some() {
                    let side = [Side::Left, Side::Right][i];
                    radio
                        .flush(side, pair.pipe(side))
                        .map_err(|error| (Stage::RECEIVE, error, i as u32))?;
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
