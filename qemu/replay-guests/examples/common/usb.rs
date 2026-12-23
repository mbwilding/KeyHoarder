pub struct DriverMock<'a> {
    pub traffic: &'a Traffic,
    pub next_in: usize,
}

pub struct Pipe<'a>(&'a Traffic);
pub struct Ep<'a> {
    info: EndpointInfo,
    traffic: &'a Traffic,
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
    fn start(self, _: u16) -> (Pipe<'a>, Pipe<'a>) {
        (Pipe(self.traffic), Pipe(self.traffic))
    }
}

impl Bus for Pipe<'_> {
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

impl ControlPipe for Pipe<'_> {
    fn max_packet_size(&self) -> usize {
        64
    }
    async fn setup(&mut self) -> [u8; 8] {
        core::future::poll_fn(|_| match self.0.descriptors.get().checked_sub(1) {
            Some(count) => {
                self.0.descriptors.set(count);
                core::task::Poll::Ready([0x81, 6, 0, 0x22, 0, 0, 255, 0])
            }
            None if self.0.configurations.get() > 0 => {
                self.0.configurations.set(self.0.configurations.get() - 1);
                core::task::Poll::Ready([0, 9, 1, 0, 0, 0, 0, 0])
            }
            None => core::task::Poll::Pending,
        })
        .await
    }
    async fn data_out(&mut self, _: &mut [u8], _: bool, _: bool) -> Result<usize, EndpointError> {
        unreachable!()
    }
    async fn data_in(&mut self, data: &[u8], _: bool, _: bool) -> Result<(), EndpointError> {
        self.0.bytes.set(self.0.bytes.get() + black_box(data).len());
        Ok(())
    }
    async fn accept(&mut self) {
        self.0.accepted.set(self.0.accepted.get() + 1);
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
