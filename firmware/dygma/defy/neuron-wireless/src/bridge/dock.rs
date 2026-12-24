use crate::{Events, ble_host::pairing::Keypad};
use dygma_protocol::Error;
use dygma_split_link::dock::Dock;

#[cfg(feature = "dock-trace")]
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[cfg(feature = "dock-trace")]
static PROGRESS: AtomicU8 = AtomicU8::new(0);

#[cfg(feature = "dock-trace")]
pub fn progress() -> u8 {
    PROGRESS.load(Relaxed)
}

#[derive(Default)]
pub struct Relay(Dock);

impl Relay {
    pub fn response(&self) -> &[u8] {
        self.0.response()
    }

    fn scan(&self, now: u32, events: &Events, keypad: &Keypad) {
        let rows = keypad.filter_keyboard(self.0.matrix().rows(), self.0.columns(), now, events);
        events.scan_rows(rows, &mut || {});
        events.set_telemetry(self.telemetry());
        #[cfg(feature = "ble-config")]
        {
            let counts = self.0.counters();
            let early = keypad.early_presses();
            events.dock_counters.set(Some(core::array::from_fn(|i| {
                let [joins, requests, status, menu, normal] = counts[i];
                [joins, requests, status, menu, normal, early[i]]
            })));
        }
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
        self.0.advertise(now, keypad.advertising());
        self.0.set_selector(keypad.selector());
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
        #[cfg(feature = "dock-trace")]
        {
            let t = self.telemetry();
            let stage = if t.left.connected && t.right.connected {
                5
            } else if t.left.connected || t.right.connected {
                4
            } else if rx.len() > 2 {
                3
            } else if self.response().len() > 2 {
                2
            } else {
                1
            };
            PROGRESS.fetch_max(stage, Relaxed);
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

#[cfg(all(test, feature = "dock-trace"))]
#[test]
fn dock_trace_retains_peer_discovery_without_key_data() {
    use dygma_protocol::{Packet, SLOT_SIZE};

    let events = Events::new();
    let pad = Keypad::mapped();
    let mut relay = Relay::default();
    let mut send = |now, rx: &[u8]| relay.transfer(now, &events, &pad, rx).unwrap();
    assert_eq!(progress(), 0);
    send(0, &[255, 255]);
    assert_eq!(progress(), 1);
    send(1, &[2, 2]);
    assert_eq!(progress(), 2);
    for (now, device, command, expected) in [
        (1, 9, 3, 3),
        (2, 9, 1, 3),
        (4, 9, 2, 4),
        (5, 10, 2, 5),
        (6, 10, 3, 5),
    ] {
        let mut rx = [0; 2 + SLOT_SIZE];
        rx[..2].copy_from_slice(&[(2 + SLOT_SIZE) as u8, 3]);
        rx[2..].copy_from_slice(
            &Packet {
                device,
                command,
                payload: &[],
                more: false,
            }
            .to_spi_slot()
            .unwrap(),
        );
        send(now, &[2, 1]);
        send(now, &rx);
        assert_eq!(progress(), expected);
        if now == 2 {
            send(3, &[2, 2]);
        }
    }
}
