//! A USB driver mock for the alarm guest: IN 1 carries keyboard reports, IN 2 configuration
//! frames and OUT 1 configuration requests.

use config_protocol::{EVENT, REPORT};
use core::{
    cell::Cell,
    future::poll_fn,
    hint::black_box,
    sync::atomic::{AtomicBool, Ordering},
    task::Poll,
};
use embassy_usb::driver::{
    Bus, ControlPipe, Direction, Driver, Endpoint, EndpointAddress, EndpointAllocError,
    EndpointError, EndpointIn, EndpointInfo, EndpointOut, EndpointType, Event, Unsupported,
};

pub static BUS_RESET: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct Traffic {
    pub verify: Option<fn(usize, &[u8])>,
    pub configurations: Cell<usize>,
    pub input: Cell<&'static [u8]>,
    pub output_len: Cell<usize>,
    pub reports: Cell<usize>,
    pub events: Cell<usize>,
}

pub struct DriverMock<'a> {
    pub traffic: &'a Traffic,
    pub next_in: usize,
}

pub struct Pipe<'a>(&'a Traffic);

pub struct Ep<'a> {
    info: EndpointInfo,
    traffic: &'a Traffic,
}

fn info(
    index: usize,
    direction: Direction,
    ep_type: EndpointType,
    size: u16,
    ms: u8,
) -> EndpointInfo {
    EndpointInfo {
        addr: EndpointAddress::from_parts(index, direction),
        ep_type,
        max_packet_size: size,
        interval_ms: ms,
    }
}

impl<'a> Driver<'a> for DriverMock<'a> {
    type EndpointOut = Ep<'a>;
    type EndpointIn = Ep<'a>;
    type Bus = Pipe<'a>;
    type ControlPipe = Pipe<'a>;

    fn alloc_endpoint_out(
        &mut self,
        ep_type: EndpointType,
        _: Option<EndpointAddress>,
        size: u16,
        ms: u8,
    ) -> Result<Ep<'a>, EndpointAllocError> {
        Ok(Ep {
            info: info(1, Direction::Out, ep_type, size, ms),
            traffic: self.traffic,
        })
    }

    fn alloc_endpoint_in(
        &mut self,
        ep_type: EndpointType,
        _: Option<EndpointAddress>,
        size: u16,
        ms: u8,
    ) -> Result<Ep<'a>, EndpointAllocError> {
        self.next_in += 1;
        Ok(Ep {
            info: info(self.next_in, Direction::In, ep_type, size, ms),
            traffic: self.traffic,
        })
    }

    fn start(self, _: u16) -> (Pipe<'a>, Pipe<'a>) {
        (Pipe(self.traffic), Pipe(self.traffic))
    }
}

impl Bus for Pipe<'_> {
    async fn enable(&mut self) {}
    async fn disable(&mut self) {}
    async fn poll(&mut self) -> Event {
        poll_fn(|_| {
            if BUS_RESET.swap(false, Ordering::SeqCst) {
                Poll::Ready(Event::Reset)
            } else {
                Poll::Pending
            }
        })
        .await
    }
    fn endpoint_set_enabled(&mut self, _: EndpointAddress, _: bool) {}
    fn endpoint_set_stalled(&mut self, _: EndpointAddress, _: bool) {}
    fn endpoint_is_stalled(&mut self, _: EndpointAddress) -> bool {
        false
    }
    async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
}

impl ControlPipe for Pipe<'_> {
    fn max_packet_size(&self) -> usize {
        64
    }
    async fn setup(&mut self) -> [u8; 8] {
        poll_fn(|_| match self.0.configurations.get().checked_sub(1) {
            Some(count) => {
                self.0.configurations.set(count);
                Poll::Ready([0, 9, 1, 0, 0, 0, 0, 0])
            }
            None => Poll::Pending,
        })
        .await
    }
    async fn data_out(&mut self, _: &mut [u8], _: bool, _: bool) -> Result<usize, EndpointError> {
        unreachable!()
    }
    async fn data_in(&mut self, data: &[u8], _: bool, _: bool) -> Result<(), EndpointError> {
        black_box(data);
        Ok(())
    }
    async fn accept(&mut self) {}
    async fn reject(&mut self) {
        unreachable!()
    }
    async fn accept_set_address(&mut self, _: u8) {
        unreachable!()
    }
}

impl Endpoint for Ep<'_> {
    fn info(&self) -> &EndpointInfo {
        &self.info
    }
    async fn wait_enabled(&mut self) {}
}

impl EndpointIn for Ep<'_> {
    async fn write(&mut self, data: &[u8]) -> Result<(), EndpointError> {
        let traffic = self.traffic;
        match self.info.addr.index() {
            1 => traffic.reports.set(traffic.reports.get() + 1),
            2 => {
                assert_eq!(data.len(), REPORT);
                if data[0] & EVENT != 0 {
                    traffic.events.set(traffic.events.get() + 1);
                } else {
                    if let Some(verify) = traffic.verify {
                        verify(traffic.output_len.get(), data);
                    }
                    traffic
                        .output_len
                        .set(traffic.output_len.get() + data.len());
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}

impl EndpointOut for Ep<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        let traffic = self.traffic;
        poll_fn(|_| {
            if traffic.input.get().is_empty() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await;
        let input = traffic.input.get();
        let n = buf.len().min(input.len());
        buf[..n].copy_from_slice(&input[..n]);
        traffic.input.set(&input[n..]);
        Ok(n)
    }
}
