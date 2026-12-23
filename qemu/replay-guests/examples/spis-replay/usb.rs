use core::{cell::Cell, future::pending, hint::black_box};
use embassy_usb::driver::{
    Bus, ControlPipe, Direction, Driver, Endpoint, EndpointAddress, EndpointAllocError,
    EndpointError, EndpointIn, EndpointInfo, EndpointOut, EndpointType, Event, Unsupported,
};

/// Endpoints in build order: keyboard HID IN 1, configuration HID IN 2 and OUT 1.
#[derive(Default)]
pub struct Traffic {
    /// Checks configuration IN response frames at their byte offset.
    #[cfg(feature = "rf-replay")]
    pub expected_config: Option<&'static [u8]>,
    #[cfg(feature = "rf-replay")]
    pub verify_config: Option<fn(usize, &[u8])>,
    #[cfg(feature = "rf-replay")]
    pub previous: Cell<[u8; 30]>,
    pub configurations: Cell<usize>,
    pub accepted: Cell<usize>,
    pub descriptors: Cell<usize>,
    pub bytes: Cell<usize>,
    /// Configuration OUT frames, delivered 64 bytes per read.
    pub input: Cell<&'static [u8]>,
    /// Configuration IN response bytes and frames.
    pub output_len: Cell<usize>,
    pub replies: Cell<usize>,
    /// Holds the next configuration IN response frame.
    pub pause: Cell<bool>,
    pub blocked: Cell<bool>,
    #[cfg(feature = "rearm-recovery")]
    pub pending_keyboard: Cell<[u8; 30]>,
    pub blocked_polls: Cell<usize>,
    pub keyboard: Cell<[u8; 30]>,
    pub keys_down: Cell<bool>,
    pub tap_edges: Cell<usize>,
    pub keyboard_reports: Cell<usize>,
    pub reports: Cell<usize>,
    /// Pushed configuration event frames, the last one kept until taken.
    pub pause_events: Cell<bool>,
    pub event: Cell<Option<[u8; 64]>>,
    pub events: Cell<usize>,
}

include!("../common/usb.rs");

#[inline(never)]
#[unsafe(no_mangle)]
fn mixed_hid() {
    black_box(108);
}

impl EndpointIn for Ep<'_> {
    async fn write(&mut self, data: &[u8]) -> Result<(), EndpointError> {
        black_box(data);
        let sent = match self.info.addr.index() {
            1 => {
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
                if data.len() == 30 && data[0] == 1 {
                    if option_env!("DEFY_MIXED_MULTI_ACTIONS").is_some() {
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
            2 if data
                .first()
                .is_some_and(|f| f & config_protocol::EVENT != 0) =>
            {
                core::future::poll_fn(|_| {
                    if self.traffic.pause_events.get() {
                        core::task::Poll::Pending
                    } else {
                        core::task::Poll::Ready(())
                    }
                })
                .await;
                assert!(
                    self.traffic
                        .event
                        .replace(Some(data.try_into().unwrap()))
                        .is_none()
                );
                &self.traffic.events
            }
            2 => {
                core::future::poll_fn(|_| {
                    if self.traffic.pause.take() {
                        core::task::Poll::Pending
                    } else {
                        core::task::Poll::Ready(())
                    }
                })
                .await;
                #[cfg(feature = "rf-replay")]
                if let Some(expected) = self.traffic.expected_config {
                    let offset = self.traffic.output_len.get();
                    assert_eq!(data, &expected[offset..offset + data.len()]);
                }
                #[cfg(feature = "rf-replay")]
                if let Some(verify) = self.traffic.verify_config {
                    verify(self.traffic.output_len.get(), data);
                }
                self.traffic
                    .output_len
                    .set(self.traffic.output_len.get() + data.len());
                &self.traffic.replies
            }
            _ => unreachable!(),
        };
        sent.set(sent.get() + 1);
        Ok(())
    }
}

impl EndpointOut for Ep<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        core::future::poll_fn(|_| {
            if self.traffic.input.get().is_empty() {
                core::task::Poll::Pending
            } else {
                core::task::Poll::Ready(())
            }
        })
        .await;
        let input = self.traffic.input.get();
        let n = buf.len().min(input.len()).min(64);
        buf[..n].copy_from_slice(&input[..n]);
        self.traffic.input.set(&input[n..]);
        Ok(n)
    }
}
