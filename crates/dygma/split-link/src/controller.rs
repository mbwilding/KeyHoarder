use crate::{
    Matrix,
    delivery::Display,
    wired::{Peers, Port, Telemetry},
};
use dygma_protocol::{Error, Packet, Side, spi::Link};

pub type Controller = SplitController<false>;
pub type WiredNeuron = SplitController<true>;

#[derive(Default)]
pub struct SplitController<const WIRED_ONLY: bool> {
    links: [Link; 2],
    wired: Peers<WIRED_ONLY>,
}

impl<const WIRED_ONLY: bool> SplitController<WIRED_ONLY> {
    #[cfg(feature = "rf-replay")]
    pub fn advertise_bluetooth(
        &mut self,
        channel: Option<crate::half_lighting::PairingLights>,
    ) -> bool {
        self.wired.advertise_bluetooth(channel)
    }

    #[cfg(feature = "rf-replay")]
    pub fn reported_columns(&self) -> u16 {
        self.wired.reported_columns()
    }

    /// Queue an explicit address synchronisation. The wire protocol has no delivery receipt.
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn request_rf_pairing(&mut self, address: dygma_protocol::rf::Address) -> bool {
        self.wired.request_rf_pairing(address)
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn take_samples(&mut self) -> (u32, [Option<crate::wired::Sample>; 2]) {
        self.wired.take_samples()
    }

    pub fn set_host_connected(&mut self, connected: bool) {
        self.wired.set_host_connected(connected);
    }

    pub fn set_both_wired(&mut self, both_wired: bool) {
        self.wired.set_both_wired(both_wired);
    }

    pub fn set_battery_saving(&mut self, mode: u8) {
        self.wired.set_battery_saving(mode);
    }

    pub fn set_keyscan_interval(&mut self, value: u8) {
        self.wired.set_keyscan_interval(value);
    }

    pub fn matrix(&self) -> &Matrix {
        self.wired.matrix()
    }

    pub fn telemetry(&self) -> Telemetry {
        self.wired.telemetry()
    }

    pub fn connected(&self, port: Port) -> Option<Side> {
        self.wired.connected(port)
    }

    pub fn disconnect(&mut self, port: Port) {
        self.wired.reset_port(port);
        self.links[port.index()] = Link::default();
    }

    pub fn tick(&mut self, now_ms: u32) {
        let expired = self.wired.tick(now_ms);
        self.reset_expired(expired);
    }

    fn reset_expired(&mut self, expired: [bool; 2]) {
        #[cfg(feature = "spi-diagnostics")]
        for (port, stale) in [Port::One, Port::Two].into_iter().zip(expired) {
            if stale {
                crate::diagnostics::port(port).expired();
            }
        }
        for (link, expired) in self.links.iter_mut().zip(expired) {
            if expired {
                *link = Link::default();
            }
        }
    }

    pub fn rearm(&self, port: Port) -> Option<(dygma_protocol::spi::Rearm, u32, u32)> {
        let last = self.wired.last_activity(port)?;
        let plan = self.links[port.index()].rearm();
        Some((plan, last, self.wired.disconnect_ms(port) / 2))
    }

    pub fn response(&self, port: Port) -> &[u8] {
        self.links[port.index()].response()
    }

    /// Finish one SPI transaction. Valid slots are processed even if a neighbour fails.
    pub fn transfer(&mut self, port: Port, now_ms: u32, rx: &[u8]) -> Result<(), Error> {
        self.transfer_each(port, now_ms, rx, |_| {})
    }

    /// Observe timeouts and each slot separately so a short tap survives batching.
    pub fn transfer_each(
        &mut self,
        port: Port,
        now_ms: u32,
        rx: &[u8],
        mut scan: impl FnMut(&Matrix),
    ) -> Result<(), Error> {
        self.finish_link(port, now_ms, rx)?;
        scan(self.matrix());
        let mut result = Ok(());
        while let Some(received) = self.dispatch_next(port) {
            result = result.and(received);
            scan(self.matrix());
        }
        result
    }

    /// Prepare the next wire reply. Dispatch buffered slots after rearming both ports.
    pub fn finish_link(&mut self, port: Port, now_ms: u32, rx: &[u8]) -> Result<(), Error> {
        self.finish(port, now_ms, rx, None)
    }

    pub fn finish_lit(
        &mut self,
        port: Port,
        now_ms: u32,
        rx: &[u8],
        display: &mut Display,
    ) -> Result<(), Error> {
        self.wired
            .mark_lighting(core::mem::take(&mut display.dirty), display.sleep.take());
        self.finish(port, now_ms, rx, Some(display))
    }

    fn finish(
        &mut self,
        port: Port,
        now_ms: u32,
        rx: &[u8],
        display: Option<&Display>,
    ) -> Result<(), Error> {
        let expired = self.wired.activity(port, now_ms);
        self.reset_expired(expired);
        let link = &mut self.links[port.index()];
        let lighting = display.filter(|d| self.wired.has_lighting(port, &d.state));
        if let Some(mut reply) = self.wired.peek(port) {
            reply.more |= lighting.is_some();
            link.replace_tx(Some(reply.to_spi_slot()?));
            link.transfer(rx);
            if link.can_queue() {
                self.wired.pop(port);
            }
        } else {
            link.replace_tx(None);
            link.transfer_with(
                rx,
                lighting.map(|display| || self.wired.lighting_slot(port, &display.state, true)),
            );
        }

        Ok(())
    }

    pub fn dispatch_next(&mut self, port: Port) -> Option<Result<(), Error>> {
        self.dispatch_next_with(port, |_, _| {})
    }

    pub fn paired_gesture_input(&self, keyboard: &keyboard_engine::keyboard::Keyboard) -> bool {
        if !keyboard.uses_custom_map() {
            return false;
        }
        let changes = |port: Port| {
            let slot = self.links[port.index()].peek()?;
            let packet = Packet::from_spi_slot(slot).ok()?;
            let (side, keys) = packet.key_state().ok()?;
            if packet.device > 2 || self.connected(port)? != side {
                return None;
            }
            let previous = self.matrix().half(side);
            (keys != previous).then_some((side, keys, previous))
        };
        let (Some(a), Some(b)) = (changes(Port::One), changes(Port::Two)) else {
            return false;
        };
        for (side, keys, previous) in [a, b] {
            for row in 0..keys.len() {
                let mut bits = keys[row] ^ previous[row];
                while bits != 0 {
                    let offset = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let column = if side == Side::Right {
                        15 - offset
                    } else {
                        offset
                    };
                    if keyboard.gesture_edge(row * 16 + column) {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn dispatch_next_with(
        &mut self,
        port: Port,
        connected: impl FnOnce(bool, u32),
    ) -> Option<Result<(), Error>> {
        let slot = self.links[port.index()].pop()?;
        #[cfg(feature = "spi-diagnostics")]
        let was_connected = self.wired.connected(port).is_some();
        let result = Packet::from_spi_slot(&slot)
            .and_then(|packet| self.wired.receive_slot(port, packet, connected));
        #[cfg(feature = "spi-diagnostics")]
        crate::diagnostics::port(port).slot(
            result.is_err(),
            self.wired.bound(port),
            !was_connected && self.wired.connected(port).is_some(),
        );
        Some(result)
    }
}

#[cfg(any(feature = "host-model", feature = "rf-replay"))]
impl keyboard_links::Wired for Controller {
    fn telemetry(&self) -> Telemetry {
        self.telemetry()
    }
    fn connected(&self, port: Port) -> Option<Side> {
        self.connected(port)
    }
    fn take_samples(&mut self) -> (u32, [Option<crate::wired::Sample>; 2]) {
        self.take_samples()
    }
    fn battery_policy(&self, side: Side) -> crate::battery::Policy {
        crate::battery::policy(side)
    }
}
