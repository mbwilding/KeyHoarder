use crate::{Events, ble_host::pairing::Keypad};
use dygma_protocol::Error;
use dygma_split_link::dock::Dock;

#[derive(Default)]
pub struct Relay(Dock, super::bluetooth::Overlay);

impl Relay {
    pub fn response(&self) -> &[u8] {
        self.0.response()
    }

    fn scan(&self, now: u32, events: &Events, keypad: &Keypad) {
        let rows = keypad.filter_keyboard(self.0.matrix().rows(), self.0.columns(), now, events);
        events.scan_rows(rows, &mut || {});
        events.set_telemetry(self.telemetry());
    }

    pub fn telemetry(&self) -> dygma_split_link::wired::Telemetry {
        self.0.telemetry()
    }

    pub fn disconnect(&mut self, now: u32, events: &Events, keypad: &Keypad) {
        self.0 = Dock::default();
        self.scan(now, events, keypad);
    }

    pub fn tick(&mut self, now: u32, events: &Events, keypad: &Keypad) {
        self.1.update(events, Some(keypad));
        self.0.tick(now);
        self.0
            .configure(events.keyscan.take(), events.take_battery_saving());
        self.0.advertise(now, keypad.advertising());
        self.0.set_selector(keypad.selector());
        if events.scanning() {
            events
                .keyboard
                .borrow_mut()
                .tick_idle(now, false, |out| events.output(out));
        }
        events.tick(now);
        self.scan(now, events, keypad);
    }

    pub fn transfer(
        &mut self,
        now: u32,
        events: &Events,
        keypad: &Keypad,
        rx: &[u8],
    ) -> Result<(), Error> {
        self.0.transfer(now, rx, &mut events.display.borrow_mut());
        let mut result = Ok(());
        while let Some(received) = self.0.dispatch(now) {
            result = result.and(received);
            self.scan(now, events, keypad);
        }
        result
    }
}

use dygma_connection::Signals;
use dygma_split_link::wired::Port;

#[derive(Default)]
pub struct PoweredDock {
    since: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartupRoute {
    Wait,
    Wired,
    Dock,
}

impl PoweredDock {
    pub fn sample(&mut self, ms: u32, pins: [bool; 2], host: bool) -> StartupRoute {
        if host || ms > 4000 || pins == [true, true] {
            return StartupRoute::Wired;
        }
        if pins != [false, true] {
            self.since = None;
        } else if ms.wrapping_sub(*self.since.get_or_insert(ms)) >= 1500 {
            return StartupRoute::Dock;
        }
        StartupRoute::Wait
    }
}

#[derive(Default)]
pub struct Startup(Option<(Port, u32)>);

impl Startup {
    pub fn sample(&mut self, now: u32, signals: Signals) -> Option<Port> {
        if !signals.automatic_ble() {
            self.0 = None;
            return None;
        }
        let port = if signals.connectors[0] {
            Port::One
        } else {
            Port::Two
        };
        if self.0.is_none_or(|(previous, _)| previous != port) {
            self.0 = Some((port, now));
        }
        let (_, since) = self.0?;
        signals
            .automatic_ble_after(now.wrapping_sub(since))
            .then_some(port)
    }
}

pub async fn serve(
    mut socket: impl super::Socket,
    events: &Events,
    keypad: &Keypad,
    now: impl Fn() -> u32,
    mut tick: impl FnMut(&mut core::task::Context<'_>) -> Option<bool>,
) {
    use core::{future::poll_fn, pin::pin, task::Poll};
    use dygma_protocol::spi::MAX_TRANSFER;

    let mut relay = Relay::default();
    let mut rx = [0; MAX_TRANSFER];
    let mut tx = [0; MAX_TRANSFER];
    loop {
        socket.prepare(Some((
            relay.0.rearm(),
            now(),
            dygma_protocol::FAST_DISCONNECT_MS / 2,
        )));
        let len = relay.response().len();
        tx[..len].copy_from_slice(relay.response());
        let received = {
            let mut exchange = pin!(socket.exchange(&tx[..len], &mut rx));
            poll_fn(|cx| {
                if let Some(usb) = tick(cx) {
                    if usb {
                        relay.disconnect(now(), events, keypad);
                        keypad.leave_dock();
                        return Poll::Ready(None);
                    }
                    relay.tick(now(), events, keypad);
                }
                exchange.as_mut().poll(cx).map(Some)
            })
            .await
        };
        match received {
            None => return,
            Some(Some(n)) => {
                let _ = relay.transfer(now(), events, keypad, &rx[..n]);
            }
            Some(None) => {}
        }
        embassy_futures::yield_now().await;
    }
}
