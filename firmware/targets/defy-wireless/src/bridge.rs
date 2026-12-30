use crate::Events;
use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::pin,
    task::{Context, Poll},
};
use dygma_protocol::{
    Error, Side,
    spi::{MAX_TRANSFER, Rearm, SLOTS},
};
use dygma_split_link::{controller::Controller, wired::Port};
use embassy_futures::{join::join, yield_now};
use usb_composite::invalidate_polls;

// Only the two hardware sockets consult these hints. A change forces a fresh controller poll.
pub fn idle(port: Port) -> bool {
    usb_composite::idle(port.index())
}

fn publish(controller: &Controller, port: Port) {
    usb_composite::set_idle(port.index(), controller.connected(port).is_some());
}

pub trait Socket {
    fn prepare(&mut self, _plan: Option<(Rearm, u32, u32)>) {}

    /// Resolve only when DMA has released both buffers. Discard overflowed transfers.
    fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> impl Future<Output = Option<usize>>;
}

#[cfg(feature = "radio-trial")]
mod bluetooth;
#[cfg(feature = "radio-trial")]
pub(crate) use bluetooth::BluetoothState;

pub struct Bridge<'a> {
    #[cfg(feature = "radio-trial")]
    keypad: Option<&'a crate::ble_host::pairing::Keypad>,
    #[cfg(feature = "radio-trial")]
    lights: bluetooth::Overlay,
    controller: RefCell<Controller>,
    events: &'a Events,
    both_wired: Cell<bool>,
}

impl<'a> Bridge<'a> {
    fn host_connected(&self) -> bool {
        #[cfg(feature = "radio-trial")]
        if self.keypad.is_some() {
            return true;
        }
        self.events.online()
    }

    #[inline(always)]
    fn rows(
        &self,
        controller: &mut Controller,
        _now_ms: impl Fn() -> u32,
    ) -> [u16; dygma_protocol::ROWS] {
        let rows = controller.matrix().rows();
        #[cfg(feature = "radio-trial")]
        let rows = if let Some(keypad) = self.keypad {
            keypad.filter_keyboard(rows, controller.reported_columns(), _now_ms(), self.events)
        } else {
            rows
        };
        // Only a cabled switch may confirm a loader request.
        #[cfg(any(feature = "key-confirm", feature = "half-recovery"))]
        let rows = {
            let mut rows = rows;
            let port = |side| {
                [Port::One, Port::Two]
                    .into_iter()
                    .find(|&port| controller.connected(port) == Some(side))
            };
            #[cfg(target_os = "none")]
            let now = || embassy_time::Instant::now().as_millis();
            #[cfg(not(target_os = "none"))]
            let now = || u64::from(_now_ms());
            self.events
                .boot_key
                .sample(port(Side::Left), &mut rows[0], now);
            #[cfg(feature = "half-recovery")]
            self.events.maintenance.alternate_key.sample_mask(
                port(Side::Right),
                &mut rows[0],
                1 << 15,
                now,
            );
            rows
        };
        #[cfg(feature = "n2-reboot")]
        self.events.wired_sample(rows);
        #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
        let rows = {
            let mut inputs = self.events.inputs.borrow_mut();
            let rows = inputs.wired(controller, rows);
            self.events.set_telemetry(inputs.telemetry());
            rows
        };
        rows
    }
    pub fn new(events: &'a Events) -> Self {
        let bridge = Self {
            #[cfg(feature = "radio-trial")]
            keypad: None,
            #[cfg(feature = "radio-trial")]
            lights: bluetooth::Overlay::default(),
            controller: RefCell::default(),
            events,
            both_wired: Cell::default(),
        };
        #[cfg(feature = "radio-trial")]
        bridge.lights.update(events, None);
        bridge
    }

    #[cfg(feature = "radio-trial")]
    pub fn pairing(events: &'a Events, keypad: &'a crate::ble_host::pairing::Keypad) -> Self {
        Self {
            keypad: Some(keypad),
            ..Self::new(events)
        }
    }

    pub fn tick(&self, now_ms: u32, reset_high: [bool; 2]) {
        self.tick_with_service(now_ms, reset_high, &mut || {});
    }

    pub fn tick_with_service(&self, now_ms: u32, reset_high: [bool; 2], service: &mut dyn FnMut()) {
        let mut controller = self.controller.borrow_mut();
        #[cfg(feature = "radio-trial")]
        if let Some(keypad) = self.keypad
            && controller.advertise_bluetooth(keypad.advertising())
        {
            invalidate_polls();
        }
        #[cfg(feature = "radio-trial")]
        self.lights.update(self.events, self.keypad);
        controller.set_host_connected(self.host_connected());
        let both_wired = reset_high == [true; 2];
        if self.both_wired.replace(both_wired) != both_wired {
            invalidate_polls();
            controller.set_both_wired(both_wired);
        }
        controller.tick(now_ms);
        if let Some(mode) = self.events.take_battery_saving() {
            invalidate_polls();
            controller.set_battery_saving(mode);
        }
        if let Some(value) = self.events.keyscan.take() {
            invalidate_polls();
            controller.set_keyscan_interval(value);
        }
        #[cfg(all(target_os = "none", not(feature = "rf-replay")))]
        self.events.set_telemetry(controller.telemetry());
        let rows = self.rows(&mut controller, || now_ms);
        drop(controller);
        if self.events.scanning() {
            self.events
                .keyboard
                .borrow_mut()
                .tick_idle(now_ms, both_wired, |out| self.events.output(out));
        }
        self.events.tick(now_ms);
        #[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
        crate::diagnostics::completed();
        self.events.scan_rows(rows, service);
    }

    pub fn connected(&self, port: Port) -> Option<Side> {
        self.controller.borrow().connected(port)
    }

    #[cfg(feature = "half-recovery")]
    pub fn disconnect_halves(&self) {
        let mut controller = self.controller.borrow_mut();
        for port in [Port::One, Port::Two] {
            controller.disconnect(port);
        }
        invalidate_polls();
    }

    #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
    pub fn request_rf_pairing(&self, address: dygma_protocol::rf::Address) -> bool {
        let queued = self.controller.borrow_mut().request_rf_pairing(address);
        if queued {
            invalidate_polls();
        }
        queued
    }

    pub fn response(&self, port: Port, tx: &mut [u8; MAX_TRANSFER]) -> usize {
        let controller = self.controller.borrow();
        let reply = controller.response(port);
        tx[..reply.len()].copy_from_slice(reply);
        reply.len()
    }

    fn dispatch(&self, controller: &mut Controller, port: Port) -> Option<Result<(), Error>> {
        let result = controller.dispatch_next_with(port, |fresh, now| {
            if fresh {
                self.events
                    .keyboard
                    .borrow_mut()
                    .half_connected(now, |out| self.events.output(out));
                self.events.rescan.set(true);
            } else {
                self.events.enable_lighting();
            }
        });
        if result.is_some() {
            invalidate_polls();
        }
        result
    }

    pub fn transfer(&self, port: Port, now_ms: u32, rx: &[u8]) -> Result<(), Error> {
        let mut controller = self.controller.borrow_mut();
        controller.set_host_connected(self.host_connected());
        controller.finish_lit(port, now_ms, rx, &mut self.events.display.borrow_mut())?;
        publish(&controller, port);
        self.events
            .scan_rows(self.rows(&mut controller, || now_ms), &mut || {});
        let mut result = Ok(());
        while let Some(received) = self.dispatch(&mut controller, port) {
            result = result.and(received);
            self.events
                .scan_rows(self.rows(&mut controller, || now_ms), &mut || {});
        }
        #[cfg(all(target_os = "none", not(feature = "rf-replay")))]
        self.events.set_telemetry(controller.telemetry());
        result
    }

    pub async fn run(&self, one: impl Socket, two: impl Socket, now_ms: impl Fn() -> u32) -> ! {
        self.drive(
            one,
            two,
            now_ms,
            None::<fn(&mut Context<'_>, &mut dyn FnMut())>,
        )
        .await
    }

    pub async fn run_with_housekeeping(
        &self,
        one: impl Socket,
        two: impl Socket,
        now_ms: impl Fn() -> u32,
        housekeeping: impl FnMut(&mut Context<'_>, &mut dyn FnMut()),
    ) -> ! {
        self.drive(one, two, now_ms, Some(housekeeping)).await
    }

    async fn drive(
        &self,
        one: impl Socket,
        two: impl Socket,
        now_ms: impl Fn() -> u32,
        mut housekeeping: Option<impl FnMut(&mut Context<'_>, &mut dyn FnMut())>,
    ) -> ! {
        let completed = [Cell::new(false), Cell::new(false)];
        let mut sockets = pin!(join(
            self.serve(Port::One, one, &now_ms, &completed[0]),
            self.serve(Port::Two, two, &now_ms, &completed[1]),
        ));
        let mut order = [Port::One, Port::Two];
        poll_fn(|cx| {
            let mut paired = false;
            // Check both buses between slots, but bound the work before USB gets a turn.
            for round in 0..=2 * SLOTS {
                let _ = sockets.as_mut().poll(cx);
                let mut controller = self.controller.borrow_mut();
                let one = completed[0].replace(false);
                let two = completed[1].replace(false);
                let progress = one || two;
                if progress && !paired {
                    self.events
                        .scan_rows(self.rows(&mut controller, &now_ms), &mut || {});
                }
                if round == 2 * SLOTS {
                    cx.waker().wake_by_ref();
                    break;
                }
                let first = !paired
                    && round + 1 < 2 * SLOTS
                    && one
                    && two
                    && self.events.online()
                    && controller.paired_gesture_input(&self.events.keyboard.borrow());
                let Some(port) = order
                    .into_iter()
                    .find(|&port| self.dispatch(&mut controller, port).is_some())
                else {
                    if progress {
                        continue;
                    }
                    break;
                };
                if port == order[0] {
                    order.swap(0, 1);
                }
                if first {
                    paired = true;
                    continue;
                }
                paired = false;
                let rows = self.rows(&mut controller, &now_ms);
                drop(controller);
                self.events.scan_rows(rows, &mut || {
                    let _ = sockets.as_mut().poll(cx);
                });
            }
            #[cfg(all(target_os = "none", not(feature = "rf-replay")))]
            self.events
                .set_telemetry(self.controller.borrow().telemetry());
            if let Some(task) = &mut housekeeping {
                let mut socket_cx = Context::from_waker(cx.waker());
                task(cx, &mut || {
                    if !completed.iter().all(Cell::get) {
                        let _ = sockets.as_mut().poll(&mut socket_cx);
                    }
                });
                // Rearm now and defer slot dispatch to the next bounded turn.
                let _ = sockets.as_mut().poll(cx);
                if completed.iter().any(Cell::get) {
                    cx.waker().wake_by_ref();
                }
            }
            Poll::Pending
        })
        .await
    }

    async fn serve(
        &self,
        port: Port,
        mut socket: impl Socket,
        now_ms: impl Fn() -> u32,
        completed: &Cell<bool>,
    ) -> ! {
        let mut rx = [0; MAX_TRANSFER];
        let mut tx = [0; MAX_TRANSFER];
        loop {
            socket.prepare(self.controller.borrow().rearm(port));
            let len = self.response(port, &mut tx);
            let count = socket.exchange(&tx[..len], &mut rx).await;
            while completed.get() {
                yield_now().await;
            }
            let received = count.and_then(|n| rx.get(..n)).unwrap_or_default();
            let mut controller = self.controller.borrow_mut();
            controller.set_host_connected(self.host_connected());
            let _ = controller.finish_lit(
                port,
                now_ms(),
                received,
                &mut self.events.display.borrow_mut(),
            );
            publish(&controller, port);
            completed.set(true);
        }
    }
}

#[cfg(all(
    feature = "radio-trial",
    any(not(target_os = "none"), feature = "dock-replay")
))]
pub mod dock;
