#![no_std]

//! S140 HID peripheral event handling shared by the nRF52 controllers.
pub mod pairing;
use usb_composite::bluetooth::{
    Connection, Error, Event, NotifyError,
    gatt::{Service, payload_limit},
};

pub const VENDOR_UUIDS: u8 = cfg!(feature = "ble-config") as u8;

const DISCONNECTED: u16 = 0x11;
const SECURITY: u16 = 0x1a;
const CLIENT_TIMEOUT: u16 = 0x3b;
const WRITE: u16 = 0x50;
const MTU_REQUEST: u16 = 0x55;
const SERVER_TIMEOUT: u16 = 0x56;
const NOTIFIED: u16 = 0x57;

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Action {
    Ignore,
    Encrypted { payload_limit: usize },
    Deliver(Event),
    Close,
}

pub struct Link {
    handle: u16,
    server_mtu: u16,
    mtu: u16,
    encrypted: bool,
    paired_level: Option<u8>,
    closed: bool,
}

pub struct Session<'a> {
    link: Link,
    connection: Connection<'a>,
}

impl<'a> Session<'a> {
    pub fn restore_subscriptions<E>(
        mut self,
        service: &Service,
        mut read: impl FnMut(u16, u16) -> Result<bool, E>,
    ) -> Result<Self, E> {
        for (input, cccd) in service.subscriptions() {
            self.connection
                .subscribe(input, read(self.link.handle, cccd)?);
        }
        Ok(self)
    }

    pub fn events(&self) -> &'a usb_composite::Events {
        self.connection.events()
    }

    /// The stack event receive must be cancellation safe and return None on link loss.
    pub async fn run<B: AsRef<[u8]>>(
        self,
        service: &Service,
        mut receive: impl AsyncFnMut() -> Option<B>,
        mut reply: impl FnMut(u16, u16) -> bool,
        mut notify: impl FnMut(u16, u16, &[u8]) -> Result<(), NotifyError>,
    ) -> Result<(), Error> {
        let Self {
            mut link,
            connection,
        } = self;
        let handle = link.handle;
        connection
            .run(
                payload_limit(link.mtu),
                async || loop {
                    let packet = receive().await?;
                    match link.receive(service, packet.as_ref(), &mut reply) {
                        Action::Deliver(event) => return Some(event),
                        Action::Close => return None,
                        Action::Ignore | Action::Encrypted { .. } => (),
                    }
                },
                |input, data| notify(handle, service.input_handle(input), data),
            )
            .await
    }
}

fn word(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

impl Link {
    pub fn paired(&self) -> bool {
        self.paired_level.is_some() && self.encrypted && !self.closed
    }

    pub fn bind(self, events: &mut usb_composite::Events) -> Option<Session<'_>> {
        self.bind_endpoint(usb_composite::bluetooth::Endpoint::new(events))
    }

    pub fn bind_endpoint(
        self,
        endpoint: usb_composite::bluetooth::Endpoint<'_>,
    ) -> Option<Session<'_>> {
        (self.encrypted && !self.closed).then(|| Session {
            link: self,
            connection: endpoint.encrypted(),
        })
    }

    pub fn new(handle: u16, server_mtu: u16) -> Option<Self> {
        (handle < 0xfffe && (23..=247).contains(&server_mtu)).then_some(Self {
            handle,
            server_mtu,
            mtu: 23,
            encrypted: false,
            paired_level: None,
            closed: false,
        })
    }

    /// Feed one complete sd_ble_evt_get result. The reply must confirm sd_ble_gatts_exchange_mtu_reply.
    pub fn receive(
        &mut self,
        service: &Service,
        bytes: &[u8],
        reply: impl FnOnce(u16, u16) -> bool,
    ) -> Action {
        if self.closed {
            return Action::Close;
        }
        let action = self.decode(service, bytes, reply).unwrap_or(Action::Close);
        self.closed = action == Action::Close;
        action
    }

    fn decode(
        &mut self,
        service: &Service,
        bytes: &[u8],
        reply: impl FnOnce(u16, u16) -> bool,
    ) -> Option<Action> {
        let data = bytes.get(..usize::from(word(bytes, 2)?))?;
        data.get(..4)?;
        let id = word(data, 0)?;
        if !matches!(
            id,
            DISCONNECTED
                | SECURITY
                | CLIENT_TIMEOUT
                | WRITE
                | MTU_REQUEST
                | SERVER_TIMEOUT
                | NOTIFIED
        ) || word(data, 4)? != self.handle
        {
            return Some(Action::Ignore);
        }
        let event = match id {
            DISCONNECTED | CLIENT_TIMEOUT | SERVER_TIMEOUT => return Some(Action::Close),
            SECURITY => {
                let &[mode, size] = data.get(8..)?.first_chunk()?;
                if !matches!(mode, 0x21 | 0x31 | 0x41)
                    || !(7..=16).contains(&size)
                    || self
                        .paired_level
                        .is_some_and(|level| (mode, size) != (level, 16))
                {
                    return Some(Action::Close);
                }
                if self.encrypted {
                    return Some(Action::Ignore);
                }
                self.encrypted = true;
                return Some(Action::Encrypted {
                    payload_limit: payload_limit(self.mtu),
                });
            }
            MTU_REQUEST => {
                let peer = word(data, 6)?;
                if peer < 23 || !reply(self.handle, self.server_mtu) {
                    return Some(Action::Close);
                }
                self.mtu = peer.min(self.server_mtu);
                self.encrypted
                    .then_some(Event::PayloadLimit(payload_limit(self.mtu)))
            }
            _ if !self.encrypted => None,
            WRITE => {
                let size = usize::from(word(data, 16)?);
                let value = data.get(18..18 + size)?;
                if matches!(data[12], 1 | 2) && data[13] == 0 {
                    service.write(word(data, 6)?, word(data, 14)?, value)
                } else {
                    None
                }
            }
            NOTIFIED if *data.get(6)? > 0 => Some(Event::Credit),
            _ => None,
        };
        Some(event.map_or(Action::Ignore, Action::Deliver))
    }
}

#[cfg(any(not(target_os = "none"), feature = "ble-config"))]
impl<'a> Session<'a> {
    pub fn configuration(&self) -> Option<usb_composite::bluetooth::configuration::Channel<'a>> {
        (self.link.paired())
            .then(|| usb_composite::bluetooth::configuration::Channel::paired(self.events()))
    }
}

#[cfg(all(target_os = "none", feature = "ble-config"))]
pub mod configuration;
#[cfg(target_os = "none")]
pub mod gatt;
