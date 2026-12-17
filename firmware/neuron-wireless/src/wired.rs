use crate::Events;
use core::cell::RefCell;
use defy_core::{controller::Controller, wired::Port};
use defy_protocol::{Error, Side, spi::MAX_TRANSFER};

pub trait Socket {
    /// Resolve only when DMA has released both buffers. Discard overflowed transfers.
    fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> impl Future<Output = Option<usize>>;
}

pub struct Bridge<'a> {
    controller: RefCell<Controller>,
    events: &'a Events,
}

impl<'a> Bridge<'a> {
    pub fn new(events: &'a Events) -> Self {
        Self {
            controller: RefCell::default(),
            events,
        }
    }

    pub fn tick(&self, now_ms: u32, reset_high: [bool; 2]) {
        let mut controller = self.controller.borrow_mut();
        controller.set_host_connected(self.events.online());
        controller.set_both_wired(reset_high == [true; 2]);
        controller.tick(now_ms);
        self.events.scan(controller.matrix());
    }

    pub fn connected(&self, port: Port) -> Option<Side> {
        self.controller.borrow().connected(port)
    }

    pub fn response(&self, port: Port, tx: &mut [u8; MAX_TRANSFER]) -> usize {
        let controller = self.controller.borrow();
        let reply = controller.response(port);
        tx[..reply.len()].copy_from_slice(reply);
        reply.len()
    }

    pub fn transfer(&self, port: Port, now_ms: u32, rx: &[u8]) -> Result<(), Error> {
        let mut controller = self.controller.borrow_mut();
        controller.set_host_connected(self.events.online());
        controller.transfer_each(port, now_ms, rx, |matrix| self.events.scan(matrix))
    }

    pub async fn serve(&self, port: Port, mut socket: impl Socket, now_ms: impl Fn() -> u32) -> ! {
        let mut rx = [0; MAX_TRANSFER];
        let mut tx = [0; MAX_TRANSFER];
        loop {
            let len = self.response(port, &mut tx);
            let count = socket.exchange(&tx[..len], &mut rx).await;
            let received = count.and_then(|n| rx.get(..n));
            let _ = self.transfer(port, now_ms(), received.unwrap_or_default());
            if received.is_none() {
                embassy_futures::yield_now().await;
            }
        }
    }
}
