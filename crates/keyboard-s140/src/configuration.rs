use crate::gatt::{notify, subscription};
use core::{cell::Cell, convert::Infallible};
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel, signal::Signal};
use keyboard_settings::Configuration;
use usb_composite::{
    Platform,
    bluetooth::{
        configuration::{BLE_REPORT, Channel, FIRST},
        gatt::Service,
    },
};

struct Route {
    input: u16,
    output: u16,
    cccd: u16,
    enabled: Cell<bool>,
}

pub struct Pipe<'a> {
    session: Cell<Option<Channel<'a>>>,
    handle: u16,
    routes: [Route; 2],
    frames: channel::Channel<NoopRawMutex, (u8, [u8; BLE_REPORT]), 36>,
    credit: Signal<NoopRawMutex, ()>,
}

impl<'a> Pipe<'a> {
    pub fn new(session: Option<Channel<'a>>, service: &Service, handle: u16) -> Self {
        Self {
            session: Cell::new(session),
            handle,
            routes: service.config_handles().map(|(input, output)| Route {
                input: input.value,
                output,
                cccd: input.cccd,
                enabled: Cell::new(subscription(handle, input.cccd).unwrap_or(false)),
            }),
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
        for (i, route) in self.routes.iter().enumerate() {
            if attr == route.cccd {
                route.enabled.set(p[18..] == [1, 0]);
                self.credit.signal(());
            } else if attr == route.output
                && route.enabled.get()
                && let Ok(frame) = p[18..].try_into()
            {
                let _ = self.frames.try_send((i as u8, frame));
            }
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
        let mut active = 0;
        loop {
            let mut message = match select(self.frames.receive(), channel.next_event()).await {
                Either::First((index, frame)) => {
                    if !self.routes[index as usize].enabled.get() {
                        continue;
                    }
                    if frame[0] & FIRST != 0 {
                        active = index;
                    } else if index != active {
                        continue;
                    }
                    let Ok(Some(message)) = channel.receive(&frame, settings, storage).await else {
                        continue;
                    };
                    message
                }
                Either::Second(message) => message,
            };
            let route = &self.routes[active as usize];
            loop {
                for frame in message.reports() {
                    while route.enabled.get() {
                        match notify(self.handle, route.input, &frame) {
                            Ok(()) => break,
                            Err(19) => self.credit.wait().await,
                            Err(_) => {
                                route.enabled.set(false);
                                break;
                            }
                        }
                    }
                }
                if !route.enabled.get() || !message.advance(settings) {
                    break;
                }
            }
        }
    }
}
