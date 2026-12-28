extern crate std;

use super::*;
use std::vec::Vec;

#[test]
fn live_keys_keep_the_firmware_row_stride_and_stay_in_bounds() {
    assert_eq!(key_bit(5, 12, 11), Some((1, 8)));
    assert_eq!(key_bit(5, 12, 12), Some((2, 1)));
    assert_eq!(key_bit(8, 16, 127), Some((15, 128)));
    for (rows, columns, index) in [
        (0, 12, 0),
        (5, 0, 0),
        (5, 17, 0),
        (5, 12, 60),
        (9, 16, 128),
        (5, 12, usize::MAX),
    ] {
        assert_eq!(key_bit(rows, columns, index), None);
    }
}

fn roundtrip(id: u16, event: bool, message: &[u8]) -> Vec<u8> {
    let mut assembler = Assembler::<MAX_MESSAGE>::default();
    let mut out = None;
    let frames: Vec<_> = frames(id, event, message).collect();
    for (i, frame) in frames.iter().enumerate() {
        let got = assembler.push(frame).unwrap();
        if i + 1 < frames.len() {
            assert!(got.is_none());
        } else {
            let got = got.unwrap();
            assert_eq!((got.id, got.event), (id, event));
            out = Some(got.bytes.to_vec());
        }
    }
    out.unwrap()
}

#[test]
fn messages_split_and_reassemble_at_every_length() {
    for len in [
        0,
        1,
        PAYLOAD - 1,
        PAYLOAD,
        PAYLOAD + 1,
        3 * PAYLOAD,
        MAX_MESSAGE,
    ] {
        let message: Vec<u8> = (0..len).map(|i| i as u8).collect();
        assert_eq!(roundtrip(0x1234, len % 2 == 0, &message), message);
        assert_eq!(
            frames(1, false, &message).count(),
            len.div_ceil(PAYLOAD).max(1)
        );
    }
}

#[test]
fn bad_sequences_and_overflow_are_dropped_and_recover() {
    let message = [7u8; 3 * PAYLOAD];
    let frames: Vec<_> = frames(9, false, &message).collect();
    let mut assembler = Assembler::<MAX_MESSAGE>::default();
    assert_eq!(assembler.push(&frames[1]).err(), Some(FrameError::Sequence));
    assembler.push(&frames[0]).unwrap();
    assert_eq!(assembler.push(&frames[2]).err(), Some(FrameError::Sequence));
    let mut other = frames[1];
    other[1] = 8;
    assembler.push(&frames[0]).unwrap();
    assert_eq!(assembler.push(&other).err(), Some(FrameError::Sequence));
    assert_eq!(roundtrip(9, false, &message), message);
    let mut small = Assembler::<PAYLOAD>::default();
    small.push(&frames[0]).unwrap();
    assert_eq!(small.push(&frames[1]).err(), Some(FrameError::Overflow));
    let mut long = frames[0];
    long[4] = PAYLOAD as u8 + 1;
    assert_eq!(small.push(&long).err(), Some(FrameError::Header));
    assert_eq!(small.push(&[1, 2]).err(), Some(FrameError::Header));
}

#[test]
fn requests_and_responses_round_trip_through_postcard() {
    let data = [1u8, 2, 3, 4];
    let requests = [
        Request::Describe,
        Request::ReadTable {
            table: Table::Keys,
            offset: 160,
            len: 448,
        },
        Request::WriteTable {
            table: Table::Macros,
            offset: 2,
            data: &data,
        },
        Request::WriteScalar {
            index: 3,
            value: 65535,
        },
        Request::WriteLayerName {
            layer: 2,
            name: "Gaming",
        },
        Request::Loader(LoaderStep::Arm),
        Request::Maintenance(Maintenance::RestartController),
        Request::Maintenance(Maintenance::RestartHalves),
        Request::Maintenance(Maintenance::RightRecovery(LoaderStep::Arm)),
        Request::Maintenance(Maintenance::LeftRecovery(LoaderStep::Arm)),
        Request::Maintenance(Maintenance::UpdateHalves(LoaderStep::Arm)),
    ];
    let mut buf = [0u8; MAX_MESSAGE];
    for request in requests {
        let bytes = encode(&request, &mut buf).unwrap();
        assert_eq!(decode::<Request<'_>>(bytes), Some(request));
    }
    let table = [9u8; MAX_CHUNK];
    let responses = [
        Response::Table(&table),
        Response::Description(Description {
            protocol: VERSION,
            vendor: "example",
            model: "split",
            board: "controller",
            version: "0.1.0",
            rows: 5,
            columns: 16,
            layers: 10,
            scalars: 35,
            tables: [1600, 1548, 578, 2048, 64, 1780],
            layer_name_bytes: 12,
            chip_id: Some([1, 2]),
            chip_info: None,
        }),
        Response::Telemetry([
            Side {
                connected: true,
                device: 3,
                level: Some(80),
                status: None,
                version: Some(0x0206_0000),
            },
            Side::default(),
        ]),
        Response::Pages(Pages::Scanned {
            loader: 0x77000,
            blank: [true, false],
        }),
        Response::Rejected(Reason::OutOfRange),
        Response::Layers { active: 5, top: 2 },
    ];
    for response in responses {
        let bytes = encode(&response, &mut buf).unwrap();
        assert!(bytes.len() <= MAX_MESSAGE);
        assert_eq!(decode::<Response<'_>>(bytes), Some(response));
    }
    assert_eq!(decode::<Request<'_>>(&[0xff, 0xff]), None);
}

#[test]
fn the_report_descriptor_declares_64_byte_reports_on_the_vendor_page() {
    assert_eq!(&REPORT_DESCRIPTOR[..3], &[0x06, 0x60, 0xff]);
    assert_eq!(REPORT_DESCRIPTOR.iter().filter(|&&b| b == 0x40).count(), 2);
    assert_eq!(*REPORT_DESCRIPTOR.last().unwrap(), 0xc0);
}

#[test]
fn live_event_numbers_survive_retiring_event_one() {
    let mut buf = [0; 64];
    let absent = Battery {
        connected: false,
        level: None,
        status: None,
    };
    for (event, number) in [
        (Event::Layer(7), 0),
        (Event::Save(SaveState::Saved), 2),
        (Event::Keys([0; KEY_BYTES]), 3),
        (Event::Battery([absent; 2]), 4),
        (Event::Telemetry([Side::default(); 2]), 5),
        (Event::Voltage([3972, 3984]), 6),
        (
            Event::Overlay {
                toggle: true,
                held: false,
            },
            7,
        ),
    ] {
        let bytes = encode(&event, &mut buf).unwrap();
        assert_eq!(bytes[0], number);
        assert_eq!(decode::<Event>(bytes), Some(event));
    }
    assert_eq!(decode::<Event>(&[1, 4, 2]), Some(Event::Reserved([4, 2])));
}

#[test]
fn bluetooth_round_trips_and_drops_incomplete_messages() {
    let mut rx = Assembler::<MAX_MESSAGE>::default();
    let buf = [42; MAX_MESSAGE];
    for size in 0..=MAX_MESSAGE {
        for (id, event) in [(0, true), (7, false)] {
            let mut count = 0;
            for frame in bluetooth_frames(id, event, &buf[..size]) {
                if let Some(m) = rx.push_bluetooth(&frame).unwrap() {
                    assert_eq!((m.id, m.event, m.bytes), (id, event, &buf[..size]));
                    count += 1;
                }
            }
            assert_eq!(count, 1);
        }
    }
    let frames: Vec<_> = bluetooth_frames(1, false, &buf[..20]).collect();
    for (index, bad) in [
        (0, LAST | EVENT),
        (0, 128),
        (1, 0),
        (3, 0),
        (4, 16),
        (19, 1),
    ] {
        assert!(rx.push_bluetooth(&frames[0]).unwrap().is_none());
        let mut corrupt = frames[1];
        corrupt[index] = bad;
        assert!(rx.push_bluetooth(&corrupt).is_err());
        assert!(rx.push_bluetooth(&frames[1]).is_err());
    }
    for size in 0..BLE_REPORT {
        assert!(rx.push_bluetooth(&frames[0][..size]).is_err());
    }
}

#[test]
fn the_update_request_keeps_its_number() {
    let mut buf = [0; MAX_MESSAGE];
    let request = Request::Maintenance(Maintenance::UpdateHalves(LoaderStep::Arm));
    assert_eq!(encode(&request, &mut buf).unwrap()[1..], [9, 1]);
}

#[test]
fn telemetry_subscriptions_append_to_the_original_protocol() {
    let mut buf = [0; MAX_MESSAGE];
    for (request, bytes) in [
        (Request::WatchBattery { on: true }, &[29, 1][..]),
        (Request::Snapshot, &[31]),
        (Request::ReadRecord, &[32]),
        (Request::WatchTelemetry { on: true }, &[33, 1]),
    ] {
        assert_eq!(encode(&request, &mut buf).unwrap(), bytes);
        assert_eq!(decode::<Request<'_>>(bytes), Some(request));
    }
}

#[test]
fn only_recognised_connected_links_define_a_route() {
    for (device, link) in [
        (1, Some(Link::Cable)),
        (2, Some(Link::Cable)),
        (3, Some(Link::Radio)),
        (4, Some(Link::Radio)),
        (9, Some(Link::Bluetooth)),
        (10, Some(Link::Bluetooth)),
        (0, None),
        (u16::MAX, None),
    ] {
        let mut side = Side {
            device,
            ..Side::default()
        };
        assert_eq!(side.link(), None);
        side.connected = true;
        assert_eq!(side.link(), link);
    }
}

#[test]
fn side_links_keep_original_device_numbers_on_the_wire() {
    for (link, devices) in [
        (Link::Cable, [1, 2]),
        (Link::Radio, [3, 4]),
        (Link::Bluetooth, [9, 10]),
    ] {
        let info = keyboard_links::Info {
            connected: true,
            link,
            ..Default::default()
        };
        let sides = Side::telemetry(keyboard_links::Telemetry {
            left: info,
            right: info,
        });
        assert_eq!(sides.map(|s| s.device), devices);
        assert_eq!(sides.map(|s| s.link()), [Some(link); 2]);
    }
    assert_eq!(
        Side::telemetry(keyboard_links::Telemetry::new()),
        [Side::default(); 2]
    );
}
