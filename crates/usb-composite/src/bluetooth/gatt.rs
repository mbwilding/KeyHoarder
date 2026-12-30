//! HID service for a single encrypted link. The stack owns the attribute database.
use super::{Event, Input, Protocol};
use hid_reports::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID, REPORT_MAP};

#[cfg(feature = "ble-config")]
pub use config_protocol::gatt as config;

pub const HID_SERVICE: u16 = 0x1812;
pub const REPORT_REFERENCE: u16 = 0x2908;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Characteristic {
    Information,
    ReportMap,
    ProtocolMode,
    ControlPoint,
    Input(Input),
    Leds(Protocol),
    #[cfg(feature = "ble-config")]
    ConfigInput,
    #[cfg(feature = "ble-config")]
    ConfigOutput,
    #[cfg(feature = "ble-config")]
    Channel,
}

#[cfg(feature = "ble-config")]
const MAP: [u8; REPORT_MAP.len() + config_protocol::BLE_DESCRIPTOR.len()] = {
    let mut out = [0; REPORT_MAP.len() + config_protocol::BLE_DESCRIPTOR.len()];
    let (hid, config) = out.split_at_mut(REPORT_MAP.len());
    hid.copy_from_slice(REPORT_MAP);
    config.copy_from_slice(config_protocol::BLE_DESCRIPTOR);
    out
};
const CHARACTERISTICS: [Characteristic; 12 + 3 * cfg!(feature = "ble-config") as usize] = [
    Characteristic::Input(Input::Keyboard),
    Characteristic::Input(Input::Mouse),
    Characteristic::Input(Input::Consumer),
    Characteristic::Input(Input::System),
    Characteristic::Input(Input::BootKeyboard),
    Characteristic::Input(Input::BootMouse),
    Characteristic::Leds(Protocol::Report),
    Characteristic::Leds(Protocol::Boot),
    Characteristic::Information,
    Characteristic::ReportMap,
    Characteristic::ProtocolMode,
    Characteristic::ControlPoint,
    #[cfg(feature = "ble-config")]
    Characteristic::ConfigInput,
    #[cfg(feature = "ble-config")]
    Characteristic::ConfigOutput,
    #[cfg(feature = "ble-config")]
    Characteristic::Channel,
];

const _: () = {
    let mut i = 0;
    while i < CHARACTERISTICS.len() {
        if let Characteristic::Input(input) = CHARACTERISTICS[i] {
            assert!(input as usize == i + 1);
        }
        i += 1;
    }
};

pub struct Properties {
    pub read: bool,
    pub write: bool,
    pub write_without_response: bool,
    pub notify: bool,
}

impl Characteristic {
    pub fn properties(self) -> Properties {
        #[cfg(feature = "ble-config")]
        if self == Self::Channel {
            return Properties {
                read: false,
                write: true,
                write_without_response: false,
                notify: true,
            };
        }
        #[cfg(feature = "ble-config")]
        if matches!(self, Self::ConfigInput | Self::ConfigOutput) {
            let output = self == Self::ConfigOutput;
            return Properties {
                read: !output,
                write: output,
                write_without_response: output,
                notify: !output,
            };
        }
        Properties {
            read: self != Self::ControlPoint,
            write: matches!(self, Self::Leds(_)),
            write_without_response: matches!(
                self,
                Self::ProtocolMode | Self::ControlPoint | Self::Leds(_)
            ),
            notify: matches!(self, Self::Input(_)),
        }
    }

    pub fn uuid(self) -> u16 {
        match self {
            #[cfg(feature = "ble-config")]
            Self::Channel => config::CHANNEL,
            #[cfg(feature = "ble-config")]
            Self::ConfigInput | Self::ConfigOutput => 0x2a4d,
            Self::Information => 0x2a4a,
            Self::ReportMap => 0x2a4b,
            Self::ProtocolMode => 0x2a4e,
            Self::ControlPoint => 0x2a4c,
            Self::Input(Input::BootKeyboard) => 0x2a22,
            Self::Input(Input::BootMouse) => 0x2a33,
            Self::Leds(Protocol::Boot) => 0x2a32,
            Self::Input(_) | Self::Leds(Protocol::Report) => 0x2a4d,
        }
    }

    pub fn reference(self) -> Option<[u8; 2]> {
        match self {
            #[cfg(feature = "ble-config")]
            Self::ConfigInput => Some([config_protocol::BLE_ID, 1]),
            #[cfg(feature = "ble-config")]
            Self::ConfigOutput => Some([config_protocol::BLE_ID, 2]),
            Self::Input(Input::BootKeyboard | Input::BootMouse) => None,
            Self::Input(input) => Some([input as u8, 1]),
            Self::Leds(Protocol::Report) => Some([KEYBOARD_REPORT_ID, 2]),
            _ => None,
        }
    }

    pub fn initial(self) -> &'static [u8] {
        match self {
            Self::Information => &[0x11, 0x01, 0, 0],
            #[cfg(feature = "ble-config")]
            Self::Channel | Self::ConfigInput | Self::ConfigOutput => {
                &[0; config_protocol::BLE_REPORT]
            }
            #[cfg(feature = "ble-config")]
            Self::ReportMap => &MAP,
            #[cfg(not(feature = "ble-config"))]
            Self::ReportMap => REPORT_MAP,
            Self::ProtocolMode => &[1],
            Self::Input(Input::Keyboard) => &[0; KEYBOARD_REPORT_BYTES - 1],
            Self::Input(Input::Consumer | Input::BootKeyboard) => &[0; 8],
            Self::Input(Input::Mouse) => &[0; 5],
            Self::Input(Input::BootMouse) => &[0; 3],
            Self::ControlPoint | Self::Leds(_) | Self::Input(Input::System) => &[0],
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Handles {
    pub value: u16,
    pub cccd: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RegistrationError<E> {
    Stack(E),
    InvalidHandles,
}

pub struct Service {
    handles: [Handles; CHARACTERISTICS.len()],
}

impl Service {
    /// Require encryption for report access and subscription changes.
    pub fn register<E>(
        mut add: impl FnMut(Characteristic) -> Result<Handles, E>,
    ) -> Result<Self, RegistrationError<E>> {
        let mut handles = [Handles::default(); CHARACTERISTICS.len()];
        for (i, item) in CHARACTERISTICS.into_iter().enumerate() {
            let h = add(item).map_err(RegistrationError::Stack)?;
            if h.value == 0
                || h.cccd == h.value
                || (h.cccd != 0) != item.properties().notify
                || handles[..i].iter().any(|prev| {
                    [prev.value, prev.cccd].contains(&h.value)
                        || h.cccd != 0 && [prev.value, prev.cccd].contains(&h.cccd)
                })
            {
                return Err(RegistrationError::InvalidHandles);
            }
            handles[i] = h;
        }
        Ok(Self { handles })
    }

    #[cfg(feature = "ble-config")]
    pub fn config_handles(&self) -> [(Handles, u16); 2] {
        let [.., input, output, channel] = self.handles;
        [(input, output.value), (channel, channel.value)]
    }
    pub fn input_handle(&self, input: Input) -> u16 {
        self.handles[input as usize - 1].value
    }

    pub fn subscriptions(&self) -> impl Iterator<Item = (Input, u16)> {
        CHARACTERISTICS
            .into_iter()
            .zip(&self.handles)
            .filter_map(|(item, handles)| match item {
                Characteristic::Input(input) => Some((input, handles.cccd)),
                _ => None,
            })
    }

    /// Only forward complete writes from this connection after the stack accepts them.
    pub fn write(&self, handle: u16, offset: u16, data: &[u8]) -> Option<Event> {
        if handle == 0 || offset != 0 {
            return None;
        }
        for (item, h) in CHARACTERISTICS.into_iter().zip(&self.handles) {
            if handle == h.cccd
                && let Characteristic::Input(input) = item
            {
                return match data {
                    [enabled @ 0..=1, 0] => Some(Event::Subscription(input, *enabled == 1)),
                    _ => None,
                };
            }
            if handle == h.value {
                return match (item, data) {
                    (Characteristic::ProtocolMode, [0]) => Some(Event::Protocol(Protocol::Boot)),
                    (Characteristic::ProtocolMode, [1]) => Some(Event::Protocol(Protocol::Report)),
                    (Characteristic::ControlPoint, [value @ 0..=1]) => {
                        Some(Event::Suspend(*value == 0))
                    }
                    (Characteristic::Leds(protocol), [leds]) => Some(Event::Leds(protocol, *leds)),
                    _ => None,
                };
            }
        }
        None
    }
}

pub fn payload_limit(att_mtu: u16) -> usize {
    usize::from(att_mtu.saturating_sub(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Events, bluetooth::Connection};
    use core::{cell::Cell, pin::pin, task::Poll};
    use embassy_futures::poll_once;
    use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};

    fn example() -> Service {
        let mut value = 99;
        Service::register(|item| {
            value -= 5;
            let cccd = if item.properties().notify {
                value + 2
            } else {
                0
            };
            Ok::<_, ()>(Handles { value, cccd })
        })
        .unwrap()
    }

    fn handles(service: &Service, item: Characteristic) -> Handles {
        service.handles[CHARACTERISTICS.iter().position(|c| *c == item).unwrap()]
    }

    #[test]
    fn map_and_report_references_match_the_shared_encoders() {
        let service = example();
        assert!(Characteristic::ReportMap.initial().starts_with(REPORT_MAP));
        assert_eq!(
            Characteristic::Leds(Protocol::Report).reference(),
            Some([1, 2])
        );
        for item in CHARACTERISTICS {
            let props = item.properties();
            #[cfg(feature = "ble-config")]
            if item == Characteristic::Channel {
                assert_eq!(item.reference(), None);
                assert_eq!(item.initial().len(), 20);
                assert!(
                    props.notify && props.write && !props.read && !props.write_without_response
                );
                let [(input, output), (channel, write)] = service.config_handles();
                assert_ne!(input.value, channel.value);
                assert_ne!(input.cccd, channel.cccd);
                assert_ne!(output, write);
                assert_eq!(channel.value, write);
                continue;
            }
            #[cfg(feature = "ble-config")]
            if matches!(
                item,
                Characteristic::ConfigInput | Characteristic::ConfigOutput
            ) {
                assert!(
                    Characteristic::ReportMap
                        .initial()
                        .ends_with(config_protocol::BLE_DESCRIPTOR)
                );
                assert_eq!(item.initial().len(), 20);
                assert_eq!(
                    item.reference(),
                    Some([5, if props.notify { 1 } else { 2 }])
                );
                assert_ne!(props.write, props.notify);
                continue;
            }
            assert_eq!(props.read, item.uuid() != 0x2a4c);
            assert_eq!(props.write, matches!(item, Characteristic::Leds(_)));
            assert_eq!(
                props.write_without_response,
                props.write || matches!(item.uuid(), 0x2a4c | 0x2a4e)
            );
            assert_eq!(props.notify, matches!(item, Characteristic::Input(_)));
        }
        for (input, len, reference) in [
            (Input::Keyboard, 29, Some([1, 1])),
            (Input::Mouse, 5, Some([2, 1])),
            (Input::Consumer, 8, Some([3, 1])),
            (Input::System, 1, Some([4, 1])),
            (Input::BootKeyboard, 8, None),
            (Input::BootMouse, 3, None),
        ] {
            let item = Characteristic::Input(input);
            assert_eq!(item.initial(), &[0; 29][..len]);
            assert_eq!(item.reference(), reference);
            assert_eq!(item.uuid() == 0x2a4d, reference.is_some());
            let h = handles(&service, item);
            assert_eq!(service.input_handle(input), h.value);
            assert_eq!(service.write(h.value, 0, &[1]), None);
            for byte in 0..=255 {
                assert_eq!(
                    service.write(h.cccd, 0, &[byte, 0]),
                    (byte <= 1).then_some(Event::Subscription(input, byte == 1))
                );
            }
            for value in [&[1][..], &[1, 1], &[1, 0, 0]] {
                assert_eq!(service.write(h.cccd, 0, value), None);
            }
        }
    }

    #[test]
    fn invalid_handles_and_incomplete_writes_cannot_change_the_session() {
        for pair in [
            Handles { value: 0, cccd: 1 },
            Handles { value: 1, cccd: 0 },
            Handles { value: 1, cccd: 1 },
            Handles { value: 1, cccd: 2 },
        ] {
            assert!(matches!(
                Service::register(|_| Ok::<_, ()>(pair)),
                Err(RegistrationError::InvalidHandles)
            ));
        }
        assert!(matches!(
            Service::register(|_| Err(12)),
            Err(RegistrationError::Stack(12))
        ));
        let service = example();
        for c in CHARACTERISTICS {
            let h = handles(&service, c);
            for attr in [h.value, h.cccd] {
                assert_eq!(service.write(attr, 1, &[1]), None);
                assert_eq!(service.write(attr, 0, &[]), None);
                assert_eq!(service.write(attr, 0, &[1, 0, 0]), None);
            }
        }
        for c in [Characteristic::ProtocolMode, Characteristic::ControlPoint] {
            let attr = handles(&service, c).value;
            for value in 2..=255 {
                assert_eq!(service.write(attr, 0, &[value]), None);
            }
        }
    }

    #[test]
    fn host_writes_and_mtu_drive_the_keyboard_until_encryption_ends() {
        let service = example();
        let mut events = Events::new();
        let mut map = [0; keyboard_engine::geometry::KEYS];
        map[0] = 4;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let connection = Connection::encrypted(&mut events);
        let producer = connection.events();
        let channel = Channel::<NoopRawMutex, Option<Event>, 8>::new();
        let send = |item, bytes: &[u8]| {
            let h = handles(&service, item);
            let attr = if h.cccd == 0 { h.value } else { h.cccd };
            channel
                .try_send(Some(service.write(attr, 0, bytes).unwrap()))
                .unwrap();
        };
        let last = Cell::new((0, 0, 0));
        let mut task = pin!(connection.run(
            payload_limit(23),
            async || channel.receive().await,
            |input, data| {
                assert_eq!(data.len(), Characteristic::Input(input).initial().len());
                last.set((
                    service.input_handle(input),
                    data.len(),
                    data[if input == Input::Keyboard { 1 } else { 2 }],
                ));
                Ok(())
            }
        ));
        send(Characteristic::Input(Input::Keyboard), &[1, 0]);
        send(Characteristic::Input(Input::BootKeyboard), &[1, 0]);
        send(Characteristic::Leds(Protocol::Report), &[2]);
        send(Characteristic::Leds(Protocol::Boot), &[7]);
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(producer.leds(), 2);
        assert_eq!(last.get(), (0, 0, 0));
        channel
            .try_send(Some(Event::PayloadLimit(payload_limit(32))))
            .unwrap();
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(last.get(), (94, 29, 0));
        let mut rows = [0; keyboard_engine::geometry::ROWS];
        rows[0] = 1;
        producer.scan_rows(rows, &mut || {});
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(last.get(), (94, 29, 16));
        send(Characteristic::ControlPoint, &[0]);
        send(Characteristic::ProtocolMode, &[0]);
        send(Characteristic::Leds(Protocol::Boot), &[3]);
        assert!(poll_once(task.as_mut()).is_pending());
        assert!(!producer.online());
        assert_eq!(producer.leds(), 3);
        send(Characteristic::ControlPoint, &[1]);
        assert!(poll_once(task.as_mut()).is_pending());
        producer.scan_rows(rows, &mut || {});
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(last.get(), (74, 8, 4));
        channel.try_send(None).unwrap();
        assert_eq!(poll_once(task.as_mut()), Poll::Ready(Ok(())));
        assert!(!producer.online());
        assert_eq!(producer.leds(), 0);
    }
}
