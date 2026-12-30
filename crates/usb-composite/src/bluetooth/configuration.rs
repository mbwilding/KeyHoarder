//! One serial request stream per paired peer. Finish each reply before taking an event.
use crate::{Events, Platform, config};
use config_protocol::{
    self as protocol, Assembler, EVENT, FrameError, MAX_CHUNK, MAX_MESSAGE, Reason, Request,
    Response,
};
pub use config_protocol::{BLE_REPORT, FIRST};
use keyboard_settings::Configuration;

pub struct Channel<'a> {
    events: &'a Events,
    input: Assembler<MAX_MESSAGE>,
}

pub struct Message {
    id: u16,
    bytes: [u8; MAX_MESSAGE],
    len: usize,
    next: Option<usize>,
}

fn next_offset(response: Response<'_>) -> Option<usize> {
    let Response::Record {
        offset,
        total,
        data,
    } = response
    else {
        return None;
    };
    let end = usize::from(offset) + data.len();
    (end < usize::from(total)).then_some(end)
}

impl Message {
    pub fn advance(&mut self, settings: &Configuration) -> bool {
        let Some(offset) = self.next.take() else {
            return false;
        };
        let mut scratch = [0; MAX_CHUNK];
        let part = config::record_part(settings.model(), offset, &mut scratch);
        self.next = next_offset(part);
        self.len = protocol::encode(&part, &mut self.bytes).unwrap().len();
        true
    }

    pub fn reports(&self) -> impl Iterator<Item = [u8; BLE_REPORT]> + '_ {
        protocol::bluetooth_frames(self.id, self.id == 0, &self.bytes[..self.len])
    }
}

impl<'a> Channel<'a> {
    pub fn paired(events: &'a Events) -> Self {
        Self {
            events,
            input: Assembler::default(),
        }
    }

    pub async fn next_event(&self) -> Message {
        loop {
            if let Some(message) = self.event() {
                return message;
            }
            self.events.config_wake.wait().await;
        }
    }
    pub fn event(&self) -> Option<Message> {
        let event = self.events.take_config_event()?;
        let mut bytes = [0; MAX_MESSAGE];
        let len = protocol::encode(&event, &mut bytes)?.len();
        Some(Message {
            id: 0,
            bytes,
            len,
            next: None,
        })
    }

    pub async fn receive(
        &mut self,
        frame: &[u8],
        settings: &mut Configuration,
        platform: &mut impl Platform,
    ) -> Result<Option<Message>, FrameError> {
        if frame.first().is_some_and(|flags| flags & EVENT != 0) {
            self.input = Assembler::default();
            return Err(FrameError::Header);
        }
        let Some(message) = self.input.push_bluetooth(frame)? else {
            return Ok(None);
        };
        let mut scratch = [0; MAX_CHUNK];
        let response = match protocol::decode::<Request<'_>>(message.bytes) {
            None => Response::Rejected(Reason::Malformed),
            Some(request) if allowed(request) => {
                let events = self.events;
                config::refresh(settings, events);
                let (mut response, after) =
                    config::handle(request, settings, events, platform, &mut scratch);
                config::finish_snapshot(&mut response, settings.model()).await;
                #[cfg(feature = "first-save")]
                if matches!(after, config::After::Save) {
                    settings.save_state = platform.save(settings).await;
                }
                debug_assert!(matches!(
                    after,
                    config::After::Nothing | config::After::Save
                ));
                config::apply_edits(settings, events).await;
                if matches!(after, config::After::Save) {
                    Response::Save(config::save_state(settings))
                } else {
                    response
                }
            }
            Some(_) => Response::Rejected(Reason::Unsupported),
        };
        let mut bytes = [0; MAX_MESSAGE];
        let len = protocol::encode(&response, &mut bytes)
            .ok_or(FrameError::Overflow)?
            .len();
        Ok(Some(Message {
            id: message.id,
            next: next_offset(response),
            bytes,
            len,
        }))
    }
}

impl Drop for Channel<'_> {
    fn drop(&mut self) {
        self.events.watch_keys(false);
        #[cfg(has_battery)]
        self.events.watch(None);
    }
}

fn allowed(request: Request<'_>) -> bool {
    use Request::*;
    matches!(
        request,
        Describe
            | Snapshot
            | ReadRecord
            | ReadTable { .. }
            | WriteTable { .. }
            | ScalarInfo { .. }
            | ReadScalar { .. }
            | WriteScalar { .. }
            | ReadLayerName { .. }
            | WriteLayerName { .. }
            | ReadScreenStatus
            | WriteScreen { .. }
            | ReadMode
            | WriteMode { .. }
            | Layers
            | MoveToLayer { .. }
            | ReadDefaultLayer
            | WriteDefaultLayer { .. }
            | ReadKeyscan
            | SaveStatus
            | Save
            | Telemetry
            | WatchBattery { .. }
            | WatchTelemetry { .. }
            | WatchKeys { .. }
    )
}

#[cfg(all(test, has_battery))]
#[test]
fn link_only_changes_reach_a_paired_host_and_stop_on_drop() {
    use embassy_futures::block_on;
    let events = Events::new();
    let mut settings = Configuration::new();
    let mut channel = Channel::paired(&events);
    let mut buf = [0; MAX_MESSAGE];
    let request = protocol::encode(&Request::WatchTelemetry { on: true }, &mut buf).unwrap();
    let frame = protocol::bluetooth_frames(1, false, request)
        .next()
        .unwrap();
    let reply = block_on(channel.receive(&frame, &mut settings, &mut crate::NoPlatform))
        .unwrap()
        .unwrap();
    assert_eq!(
        protocol::decode(&reply.bytes[..reply.len]),
        Some(Response::Done)
    );
    let mut t = keyboard_links::Telemetry::new();
    t.left.connected = true;
    t.left.level = Some(70);
    t.left.version = Some(u32::MAX);
    t.right = t.left;
    for link in [protocol::Link::Radio, protocol::Link::Bluetooth] {
        t.right.link = link;
        events.set_telemetry(t);
        let event = channel.event().unwrap();
        assert_eq!(event.id, 0);
        assert!(event.reports().count() > 1);
        assert_eq!(
            protocol::decode(&event.bytes[..event.len]),
            Some(protocol::Event::Telemetry(protocol::Side::telemetry(t)))
        );
        assert!(channel.event().is_none());
    }
    #[cfg(feature = "voltage")]
    {
        t.left.millivolts = 3972;
        t.right.millivolts = 3984;
        events.set_telemetry(t);
        let event = channel.event().unwrap();
        assert_eq!(event.reports().count(), 1);
        assert_eq!(
            protocol::decode(&event.bytes[..event.len]),
            Some(protocol::Event::Voltage([3972, 3984]))
        );
        assert!(channel.event().is_none());
    }
    drop(channel);
    t.right.link = protocol::Link::Cable;
    events.set_telemetry(t);
    assert!(events.take_config_event().is_none());
}

#[cfg(all(test, feature = "screens"))]
#[test]
fn screen_edits_arrive_atomically_over_bluetooth() {
    let mut settings = Configuration::new();
    let events = Events::new();
    let mut channel = Channel::paired(&events);
    let mut screens = keyboard_settings::Screens::factory(Default::default());
    settings.model_mut().screens = Some(screens);
    screens.layouts[1].enabled = false;
    let data = screens.layouts[1].encode();
    for (bytes, expected) in [
        (&data[..4], Response::Rejected(Reason::OutOfRange)),
        (&data[..], Response::Done),
    ] {
        let mut buf = [0; MAX_MESSAGE];
        let message = protocol::encode(
            &Request::WriteScreen {
                right: true,
                data: bytes,
            },
            &mut buf,
        )
        .unwrap();
        let mut response = None;
        for frame in protocol::bluetooth_frames(1, false, message) {
            let result = embassy_futures::block_on(channel.receive(
                &frame,
                &mut settings,
                &mut crate::NoPlatform,
            ))
            .unwrap();
            if result.is_none() {
                assert!(settings.model().screens.unwrap().layouts[1].enabled);
            }
            response = result;
        }
        let response = response.unwrap();
        assert_eq!(
            protocol::decode(&response.bytes[..response.len]),
            Some(expected)
        );
    }
    assert_eq!(settings.model().screens, Some(screens));
    assert_eq!(events.take_screens(), Some(screens));
    assert_eq!(events.take_screens(), None);
}
