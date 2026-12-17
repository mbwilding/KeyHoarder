use core::{cell::Cell, future::pending, hint::black_box};
use embassy_usb::driver::{
    Bus, ControlPipe, Direction, Driver, Endpoint, EndpointAddress, EndpointAllocError,
    EndpointError, EndpointIn, EndpointInfo, EndpointOut, EndpointType, Event, Unsupported,
};

#[derive(Default)]
pub struct Traffic {
    pub commands: Cell<bool>,
    pub blocked: Cell<bool>,
    pub replies: Cell<usize>,
    pub reports: Cell<usize>,
}

pub struct DriverMock<'a> {
    pub traffic: &'a Traffic,
    pub next_in: usize,
}

pub struct Pipe;
pub struct Ep<'a> {
    info: EndpointInfo,
    traffic: &'a Traffic,
}

impl<'a> Driver<'a> for DriverMock<'a> {
    type EndpointOut = Ep<'a>;
    type EndpointIn = Ep<'a>;
    type Bus = Pipe;
    type ControlPipe = Pipe;

    fn alloc_endpoint_out(
        &mut self,
        ep_type: EndpointType,
        _: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Ep<'a>, EndpointAllocError> {
        Ok(Ep {
            info: EndpointInfo {
                addr: EndpointAddress::from_parts(1, Direction::Out),
                ep_type,
                max_packet_size,
                interval_ms,
            },
            traffic: self.traffic,
        })
    }
    fn alloc_endpoint_in(
        &mut self,
        ep_type: EndpointType,
        _: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Ep<'a>, EndpointAllocError> {
        self.next_in += 1;
        Ok(Ep {
            info: EndpointInfo {
                addr: EndpointAddress::from_parts(self.next_in, Direction::In),
                ep_type,
                max_packet_size,
                interval_ms,
            },
            traffic: self.traffic,
        })
    }
    fn start(self, _: u16) -> (Pipe, Pipe) {
        (Pipe, Pipe)
    }
}

impl Bus for Pipe {
    async fn enable(&mut self) {}
    async fn disable(&mut self) {}
    async fn poll(&mut self) -> Event {
        pending().await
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

impl ControlPipe for Pipe {
    fn max_packet_size(&self) -> usize {
        64
    }
    async fn setup(&mut self) -> [u8; 8] {
        pending().await
    }
    async fn data_out(&mut self, _: &mut [u8], _: bool, _: bool) -> Result<usize, EndpointError> {
        unreachable!()
    }
    async fn data_in(&mut self, _: &[u8], _: bool, _: bool) -> Result<(), EndpointError> {
        unreachable!()
    }
    async fn accept(&mut self) {
        unreachable!()
    }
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
        black_box(data);
        let sent = match self.info.addr.index() {
            2 => &self.traffic.replies,
            3 if self.traffic.blocked.get() => pending().await,
            3 => &self.traffic.reports,
            _ => unreachable!(),
        };
        sent.set(sent.get() + 1);
        Ok(())
    }
}

impl EndpointOut for Ep<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        core::future::poll_fn(|_| {
            if self.traffic.commands.take() {
                core::task::Poll::Ready(())
            } else {
                core::task::Poll::Pending
            }
        })
        .await;
        buf.fill(b'\n');
        Ok(buf.len())
    }
}
