use core::{cell::Cell, future::pending, hint::black_box};
use embassy_usb::driver::{
    Bus, ControlPipe, Direction, Driver, Endpoint, EndpointAddress, EndpointAllocError,
    EndpointError, EndpointIn, EndpointInfo, EndpointOut, EndpointType, Event, Unsupported,
};

#[derive(Default)]
pub struct Traffic {
    #[cfg(any(feature = "rf-replay", feature = "settings-replay"))]
    pub expected_cdc: Option<&'static [u8]>,
    #[cfg(any(feature = "rf-replay", feature = "settings-replay"))]
    pub verify_cdc: Option<fn(usize, &[u8])>,
    #[cfg(feature = "rf-replay")]
    pub previous: Cell<[u8; 30]>,
    pub configurations: Cell<usize>,
    pub accepted: Cell<usize>,
    pub descriptors: Cell<usize>,
    pub bytes: Cell<usize>,
    pub input: Cell<&'static [u8]>,
    pub output_len: Cell<usize>,
    pub pause: Cell<bool>,
    pub commands: Cell<bool>,
    pub blocked: Cell<bool>,
    #[cfg(feature = "rearm-recovery")]
    pub pending_keyboard: Cell<[u8; 30]>,
    pub blocked_polls: Cell<usize>,
    pub replies: Cell<usize>,
    pub keyboard: Cell<[u8; 30]>,
    pub keys_down: Cell<bool>,
    pub tap_edges: Cell<usize>,
    pub keyboard_reports: Cell<usize>,
    pub reports: Cell<usize>,
    pub initial_layer: Cell<bool>,
    pub pause_lens: Cell<bool>,
    pub lens: Cell<Option<[u8; 64]>>,
    pub config_frames: Cell<usize>,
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
                core::task::Poll::Ready([0x81, 6, 0, 0x22, 2, 0, 255, 0])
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

#[inline(never)]
#[unsafe(no_mangle)]
fn mixed_hid() {
    black_box(108);
}

impl EndpointIn for Ep<'_> {
    async fn write(&mut self, data: &[u8]) -> Result<(), EndpointError> {
        black_box(data);
        let sent = match self.info.addr.index() {
            2 => {
                core::future::poll_fn(|_| {
                    if self.traffic.pause.take() {
                        core::task::Poll::Pending
                    } else {
                        core::task::Poll::Ready(())
                    }
                })
                .await;
                #[cfg(any(feature = "rf-replay", feature = "settings-replay"))]
                if let Some(expected) = self.traffic.expected_cdc {
                    let offset = self.traffic.output_len.get();
                    assert_eq!(data, &expected[offset..offset + data.len()]);
                }
                #[cfg(any(feature = "rf-replay", feature = "settings-replay"))]
                if let Some(verify) = self.traffic.verify_cdc {
                    verify(self.traffic.output_len.get(), data);
                }
                self.traffic
                    .output_len
                    .set(self.traffic.output_len.get() + data.len());
                &self.traffic.replies
            }
            3 => {
                core::future::poll_fn(|_| {
                    if self.traffic.blocked.get() {
                        #[cfg(feature = "rearm-recovery")]
                        self.traffic
                            .pending_keyboard
                            .set(data.try_into().unwrap_or_default());
                        self.traffic
                            .blocked_polls
                            .set(self.traffic.blocked_polls.get() + 1);
                        core::task::Poll::Pending
                    } else {
                        core::task::Poll::Ready(())
                    }
                })
                .await;
                if data.first() == Some(&5) {
                    if self.traffic.initial_layer.get() {
                        core::future::poll_fn(|_| {
                            if self.traffic.pause_lens.get() {
                                core::task::Poll::Pending
                            } else {
                                core::task::Poll::Ready(())
                            }
                        })
                        .await;
                        assert!(
                            self.traffic
                                .lens
                                .replace(Some(data.try_into().unwrap()))
                                .is_none()
                        );
                        return Ok(());
                    }
                    let mut initial = [0; 64];
                    initial[..4].copy_from_slice(&[5, 0xaa, 2, 0]);
                    assert_eq!(data, initial);
                    assert!(!self.traffic.initial_layer.replace(true));
                    return Ok(());
                }
                if data.len() == 30 && data[0] == 1 {
                    if option_env!("DEFY_MIXED_SUPERKEYS").is_some() {
                        mixed_hid();
                    }
                    self.traffic
                        .keyboard_reports
                        .set(self.traffic.keyboard_reports.get() + 1);
                    #[cfg(feature = "rf-replay")]
                    self.traffic.previous.set(self.traffic.keyboard.get());
                    self.traffic.keyboard.set(data.try_into().unwrap());
                    self.traffic
                        .keys_down
                        .set(data[1..].iter().any(|b| *b != 0));
                    let edges = self.traffic.tap_edges.get();
                    let pressed = data[2 + 100 / 8] & (1 << (100 % 8)) != 0;
                    if pressed != (edges % 2 == 1) {
                        self.traffic.tap_edges.set(edges + 1);
                    }
                }
                &self.traffic.reports
            }
            4 => &self.traffic.config_frames,
            _ => unreachable!(),
        };
        sent.set(sent.get() + 1);
        Ok(())
    }
}

impl EndpointOut for Ep<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        if self.info.addr.index() == 2 {
            return core::future::poll_fn(|_| core::task::Poll::Pending).await;
        }
        core::future::poll_fn(|_| {
            if !self.traffic.input.get().is_empty() || self.traffic.commands.take() {
                core::task::Poll::Ready(())
            } else {
                core::task::Poll::Pending
            }
        })
        .await;
        let input = self.traffic.input.get();
        if !input.is_empty() {
            let n = buf.len().min(input.len());
            buf[..n].copy_from_slice(&input[..n]);
            self.traffic.input.set(&input[n..]);
            return Ok(n);
        }
        buf.fill(b'\n');
        Ok(buf.len())
    }
}
