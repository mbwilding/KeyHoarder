use crate::{Events, ble_host::pairing::Keypad};
use dygma_protocol::Error;
use dygma_split_link::dock::Dock;

#[derive(Default)]
pub struct Relay(Dock);

impl Relay {
    pub fn response(&self) -> &[u8] {
        self.0.response()
    }

    fn scan(&self, now: u32, events: &Events, keypad: &Keypad) {
        let rows = keypad.filter_mapped(self.0.matrix().rows(), self.0.columns(), now, |pos| {
            events.keyboard.borrow().is_pairing_key(pos)
        });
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
        self.0.tick(now);
        self.0
            .configure(events.keyscan.take(), events.take_battery_saving());
        self.0.advertise(keypad.advertising());
        if events.online() {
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

use dygma_connection::{Action, Selector, Signals};
use dygma_split_link::wired::Port;

#[derive(Default)]
pub struct Startup(Option<(Port, u32, Selector)>);

impl Startup {
    pub fn sample(&mut self, now: u32, signals: Signals) -> Option<Port> {
        let port = match (signals.vbus, signals.connectors) {
            (Some(false), [true, false]) => Port::One,
            (Some(false), [false, true]) => Port::Two,
            _ => {
                self.0 = None;
                return None;
            }
        };
        if self.0.as_ref().is_none_or(|s| s.0 != port) {
            self.0 = Some((port, now, Selector::new(false)));
        }
        let (_, since, selector) = self.0.as_mut()?;
        let effect = selector.step_with_events(now.wrapping_sub(*since), signals);
        (effect.action == Some(Action::StartBleAndClearForce)).then_some(port)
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
