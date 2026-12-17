use crate::{
    Matrix,
    wired::{Port, Wired},
};
use defy_protocol::{Error, Packet, Side, spi::Link};

#[derive(Default)]
pub struct Controller {
    links: [Link; 2],
    wired: Wired,
}

impl Controller {
    pub fn set_host_connected(&mut self, connected: bool) {
        self.wired.set_host_connected(connected);
    }

    pub fn set_both_wired(&mut self, both_wired: bool) {
        self.wired.set_both_wired(both_wired);
    }

    pub fn matrix(&self) -> &Matrix {
        self.wired.matrix()
    }

    pub fn connected(&self, port: Port) -> Option<Side> {
        self.wired.connected(port)
    }

    pub fn tick(&mut self, now_ms: u32) {
        let ports = [Port::One, Port::Two];
        let previous = ports.map(|port| self.wired.bound(port));
        self.wired.tick(now_ms);
        for port in ports {
            if previous[port.index()] != self.wired.bound(port) {
                self.links[port.index()] = Link::default();
            }
        }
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
        self.tick(now_ms);
        scan(self.matrix());
        self.wired.activity(port, now_ms);
        let link = &mut self.links[port.index()];
        let reply = self.wired.peek(port);
        link.replace_tx(reply.map(|packet| packet.to_spi_slot()).transpose()?);
        link.transfer(rx);
        // Only advance the handshake when a read request arms the reply.
        if reply.is_some() && link.can_queue() {
            self.wired.pop(port);
        }

        let mut result = Ok(());
        while let Some(slot) = link.pop() {
            let received = Packet::from_spi_slot(&slot)
                .and_then(|packet| self.wired.receive(port, now_ms, packet));
            result = result.and(received);
            scan(self.wired.matrix());
        }
        result
    }
}
