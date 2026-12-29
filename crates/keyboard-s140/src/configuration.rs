use crate::gatt::{notify, subscription};
use core::{cell::Cell, convert::Infallible};
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel, signal::Signal};
use keyboard_settings::Configuration;
use usb_composite::{
    Platform,
    bluetooth::{configuration::Channel, gatt::Service},
};

pub struct Pipe<'a> {
    session: Cell<Option<Channel<'a>>>,
    handle: u16,
    input: u16,
    output: u16,
    cccd: u16,
    enabled: Cell<bool>,
    frames: channel::Channel<NoopRawMutex, [u8; 20], 36>,
    credit: Signal<NoopRawMutex, ()>,
}

impl<'a> Pipe<'a> {
    pub fn new(session: Option<Channel<'a>>, service: &Service, handle: u16) -> Self {
        let (input, output) = service.config_handles();
        Self {
            session: Cell::new(session),
            handle,
            input: input.value,
            output,
            cccd: input.cccd,
            enabled: Cell::new(subscription(handle, input.cccd).unwrap_or(false)),
            frames: channel::Channel::new(),
            credit: Signal::new(),
        }
    }
    pub fn accept(&self, p: &[u8]) {
        if p.len() < 6 || p[4..6] != self.handle.to_le_bytes() {
            return;
        }
        if p[..2] == [0x57, 0] {
            self.credit.signal(());
            return;
        }
        if p[..2] != [0x50, 0]
            || p.len() < 18
            || !matches!(p[12], 1 | 2)
            || p[13..16] != [0; 3]
            || usize::from(u16::from_le_bytes([p[16], p[17]])) != p.len() - 18
        {
            return;
        }
        let attr = u16::from_le_bytes([p[6], p[7]]);
        if attr == self.cccd {
            self.enabled.set(p[18..] == [1, 0]);
            self.credit.signal(());
        } else if attr == self.output
            && self.enabled.get()
            && let Ok(frame) = p[18..].try_into()
        {
            let _ = self.frames.try_send(frame);
        }
    }
    pub async fn run(
        &self,
        settings: &mut Configuration,
        storage: &mut impl Platform,
    ) -> Infallible {
        let Some(mut channel) = self.session.take() else {
            match core::future::pending::<Infallible>().await {}
        };
        loop {
            let mut message = match select(self.frames.receive(), channel.next_event()).await {
                Either::First(frame) => {
                    if !self.enabled.get() {
                        continue;
                    }
                    let Ok(Some(message)) = channel.receive(&frame, settings, storage).await else {
                        continue;
                    };
                    message
                }
                Either::Second(message) => message,
            };
            loop {
                for frame in message.reports() {
                    while self.enabled.get() {
                        match notify(self.handle, self.input, &frame) {
                            Ok(()) => break,
                            Err(19) => self.credit.wait().await,
                            Err(_) => {
                                self.enabled.set(false);
                                break;
                            }
                        }
                    }
                }
                if !self.enabled.get() || !message.advance(settings) {
                    break;
                }
            }
        }
    }
}
