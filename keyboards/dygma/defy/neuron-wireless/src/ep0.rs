use embassy_futures::yield_now;
use embassy_usb::driver::{
    ControlPipe, Driver, EndpointAddress, EndpointAllocError, EndpointError, EndpointType,
};

pub(super) struct Cooperative<D>(pub D);

impl<'d, D: Driver<'d>> Driver<'d> for Cooperative<D> {
    type EndpointOut = D::EndpointOut;
    type EndpointIn = D::EndpointIn;
    type ControlPipe = Pipe<D::ControlPipe>;
    type Bus = D::Bus;

    fn alloc_endpoint_out(
        &mut self,
        kind: EndpointType,
        addr: Option<EndpointAddress>,
        size: u16,
        interval: u8,
    ) -> Result<Self::EndpointOut, EndpointAllocError> {
        self.0.alloc_endpoint_out(kind, addr, size, interval)
    }

    fn alloc_endpoint_in(
        &mut self,
        kind: EndpointType,
        addr: Option<EndpointAddress>,
        size: u16,
        interval: u8,
    ) -> Result<Self::EndpointIn, EndpointAllocError> {
        self.0.alloc_endpoint_in(kind, addr, size, interval)
    }

    fn start(self, size: u16) -> (Self::Bus, Self::ControlPipe) {
        let (bus, inner) = self.0.start(size);
        (
            bus,
            Pipe {
                inner,
                yield_before_setup: false,
            },
        )
    }
}

pub(super) struct Pipe<P> {
    inner: P,
    yield_before_setup: bool,
}

impl<P: ControlPipe> ControlPipe for Pipe<P> {
    fn max_packet_size(&self) -> usize {
        self.inner.max_packet_size()
    }

    async fn setup(&mut self) -> [u8; 8] {
        if core::mem::take(&mut self.yield_before_setup) {
            yield_now().await;
        }
        let setup = self.inner.setup().await;
        self.yield_before_setup = true;
        setup
    }

    async fn data_out(
        &mut self,
        buf: &mut [u8],
        first: bool,
        last: bool,
    ) -> Result<usize, EndpointError> {
        self.inner.data_out(buf, first, last).await
    }

    async fn data_in(&mut self, buf: &[u8], first: bool, last: bool) -> Result<(), EndpointError> {
        self.inner.data_in(buf, first, last).await
    }

    async fn accept(&mut self) {
        self.inner.accept().await;
    }

    async fn reject(&mut self) {
        self.inner.reject().await;
    }

    async fn accept_set_address(&mut self, addr: u8) {
        self.inner.accept_set_address(addr).await;
    }
}
