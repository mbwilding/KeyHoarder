use super::*;
use config_protocol::Description;
use std::collections::VecDeque;

#[test]
fn bluetooth_uuids_match_the_configuration_service() {
    assert_eq!(
        gatt_uuid(protocol::gatt::SERVICE),
        "43f5d816-1b02-47cc-807e-26474781a72c"
    );
    assert_eq!(
        gatt_uuid(protocol::gatt::CHANNEL),
        "43f5d817-1b02-47cc-807e-26474781a72c"
    );
}

/// A fake keyboard that answers each complete request and pushes an event before every reply.
struct Fake {
    assembler: Assembler<MAX_MESSAGE>,
    out: VecDeque<[u8; REPORT]>,
    macros: Vec<u8>,
    silent: bool,
}

impl Fake {
    fn new() -> Self {
        Self {
            assembler: Assembler::default(),
            out: VecDeque::new(),
            macros: vec![0; 2048],
            silent: false,
        }
    }

    fn reply(&mut self, id: u16, response: &Response<'_>) {
        let mut buf = [0u8; MAX_MESSAGE];
        let event = protocol::encode(&Event::Layer(3), &mut buf)
            .unwrap()
            .to_vec();
        self.out.extend(protocol::frames(0, true, &event));
        let bytes = protocol::encode(response, &mut buf).unwrap().to_vec();
        self.out.extend(protocol::frames(id, false, &bytes));
    }
}

impl Transport for Fake {
    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        let Some(message) = self.assembler.push(frame).unwrap() else {
            return Ok(());
        };
        let (id, bytes) = (message.id, message.bytes.to_vec());
        if self.silent {
            return Ok(());
        }
        let mut scratch = vec![0u8; MAX_CHUNK];
        let response = match protocol::decode::<Request<'_>>(&bytes).unwrap() {
            Request::Describe => Response::Description(Description {
                protocol: protocol::VERSION,
                vendor: "dygma",
                model: "defy",
                board: "neuron-wireless",
                version: "0.1.0",
                rows: 5,
                columns: 16,
                layers: 10,
                scalars: 1,
                tables: [1600, 1548, 578, 2048, 64, 1780],
                layer_name_bytes: 12,
                chip_id: None,
                chip_info: None,
            }),
            Request::ReadTable { offset, len, .. } => {
                let (o, n) = (usize::from(offset), usize::from(len));
                scratch[..n].copy_from_slice(&self.macros[o..o + n]);
                Response::Table(&scratch[..n])
            }
            Request::WriteTable { offset, data, .. } => {
                let o = usize::from(offset);
                self.macros[o..o + data.len()].copy_from_slice(data);
                Response::Done
            }
            Request::ScalarInfo { .. } => Response::ScalarInfo {
                name: "lighting.wired.key_brightness",
                min: 0,
                max: 255,
            },
            Request::ReadScalar { .. } => Response::Scalar(9),
            Request::WriteScalar { value, .. } if value > 255 => {
                Response::Rejected(Reason::OutOfRange)
            }
            _ => Response::Done,
        };
        self.reply(id, &response);
        Ok(())
    }

    fn read(&mut self, _: Duration) -> io::Result<Option<[u8; REPORT]>> {
        Ok(self.out.pop_front())
    }
}

#[test]
fn describe_and_chunked_tables_round_trip_while_collecting_events() {
    let mut client = Client::new(Fake::new());
    let device = client.describe().unwrap();
    assert_eq!(
        (
            device.vendor.as_str(),
            device.model.as_str(),
            device.board.as_str()
        ),
        ("dygma", "defy", "neuron-wireless")
    );
    assert_eq!(device.table_len(Table::Macros), 2048);
    let data: Vec<u8> = (0..2048).map(|i| (i % 251) as u8).collect();
    client.write_table(Table::Macros, &data).unwrap();
    assert_eq!(client.read_table(Table::Macros, 2048).unwrap(), data);
    assert!(client.events.iter().all(|&e| e == Event::Layer(3)));
    assert_eq!(client.events.len(), 1 + 2 * 2048usize.div_ceil(MAX_CHUNK));
    let scalars = client.scalars(1).unwrap();
    assert_eq!(scalars[0].name, "lighting.wired.key_brightness");
    assert_eq!(scalars[0].value, 9);
}

#[test]
fn rejections_and_silence_become_errors() {
    let mut client = Client::new(Fake::new());
    assert!(matches!(
        client.write_scalar(0, 300),
        Err(Error::Rejected(Reason::OutOfRange))
    ));
    let mut fake = Fake::new();
    fake.silent = true;
    let mut client = Client::new(fake);
    client.timeout = Duration::from_millis(20);
    assert!(matches!(client.describe(), Err(Error::Timeout)));
}

#[cfg(target_os = "linux")]
#[test]
fn hidraw_discovery_matches_the_vendor_collection_only() {
    let root = std::env::temp_dir().join(format!("hidraw-find-{}", std::process::id()));
    for (name, descriptor) in [
        ("hidraw3", config_protocol::REPORT_DESCRIPTOR),
        ("hidraw2", config_protocol::BLE_DESCRIPTOR),
        ("hidraw4", &config_protocol::BLE_DESCRIPTOR[..12]),
        ("hidraw1", &[0x05, 0x01, 0x09, 0x06][..]),
    ] {
        let dir = root.join(name).join("device");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("report_descriptor"), descriptor).unwrap();
    }
    let found = hidraw::find(&root).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        found,
        vec![
            std::path::PathBuf::from("/dev/hidraw2"),
            std::path::PathBuf::from("/dev/hidraw3")
        ]
    );
    assert!(hidraw::find(&root).unwrap().is_empty());
}

#[test]
#[cfg(target_os = "linux")]
fn usb_ids_come_from_the_kernel_event() {
    let event = "DRIVER=hid-generic\nHID_ID=0003:00003297:00001977\nHID_NAME=ZSA Voyager Classic\n";
    assert_eq!(hidraw::parse_usb_id(event), Some((0x3297, 0x1977)));
    assert_eq!(hidraw::parse_usb_id("HID_ID=0003:00003297"), None);
    assert_eq!(hidraw::parse_usb_id("DRIVER=hid-generic"), None);
    assert_eq!(hidraw::parse_bluetooth_name(event), None);
    let bt = "HID_ID=0005:00000000:00000000\nHID_NAME=Dygma Defy 1\n";
    assert_eq!(hidraw::parse_usb_id(bt), None);
    assert_eq!(hidraw::parse_bluetooth_name(bt), Some("Dygma Defy 1"));
}

#[test]
fn bluetooth_events_can_interrupt_a_table_read() {
    let mut session = Session::default();
    let data = [17; MAX_CHUNK];
    let mut buf = [0; MAX_MESSAGE];
    let bytes = protocol::encode(&Response::Table(&data), &mut buf).unwrap();
    let mut frames = protocol::bluetooth_frames(9, false, bytes);
    assert!(session.accept_bluetooth(&frames.next().unwrap()).is_none());
    let keys = Event::Keys([5; protocol::KEY_BYTES]);
    let mut event_buf = [0; 24];
    let event = protocol::encode(&keys, &mut event_buf).unwrap();
    let mut parts = protocol::bluetooth_frames(0, true, event);
    assert!(session.accept_bluetooth(&parts.next().unwrap()).is_none());
    assert!(session.accept_bluetooth(&frames.next().unwrap()).is_none());
    assert!(
        matches!(session.accept_bluetooth(&parts.next().unwrap()), Some(Incoming::Event(value)) if value == keys)
    );
    let mut replies = frames.filter_map(|frame| session.accept_bluetooth(&frame));
    assert!(matches!(replies.next(), Some(Incoming::Reply { id: 9, bytes: got }) if got == bytes));
    assert!(replies.next().is_none());
}

#[test]
fn record_stream_rejects_gaps_repeats_and_changing_lengths() {
    for (offset, total) in [(0, 4), (3, 4), (2, 5), (2, 2), (2, 8193)] {
        let mut session = Session::default();
        let (id, _) = session.frames(&Request::ReadRecord).unwrap();
        let mut part = |offset, total| {
            let mut buf = [0; MAX_MESSAGE];
            let raw = protocol::encode(
                &Response::Record {
                    offset,
                    total,
                    data: &[1, 2],
                },
                &mut buf,
            )
            .unwrap();
            protocol::frames(id, false, raw).find_map(|frame| session.accept(&frame))
        };
        assert!(matches!(
            part(0, 4),
            Some(Incoming::Progress {
                done: 2,
                total: 4,
                ..
            })
        ));
        assert!(matches!(part(offset,total),Some(Incoming::Reply{bytes,..}) if bytes.is_empty()));
    }
}

#[test]
fn bluetooth_reassembles_both_sides_at_maximum_wire_size() {
    let mut session = Session::default();
    let event = Event::Telemetry(
        [protocol::Side {
            connected: true,
            device: u16::MAX,
            level: Some(100),
            status: Some(2),
            version: Some(u32::MAX),
        }; 2],
    );
    let mut buf = [0; MAX_MESSAGE];
    let bytes = protocol::encode(&event, &mut buf).unwrap();
    let mut parts = protocol::bluetooth_frames(0, true, bytes);
    assert!(
        matches!(parts.find_map(|frame|session.accept_bluetooth(&frame)), Some(Incoming::Event(value)) if value == event)
    );
}
