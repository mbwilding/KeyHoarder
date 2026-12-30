use crate::{Io, commands::Sim, request, session};
use config_protocol::{
    self as protocol, Assembler, Event, LoaderState, LoaderStep, MAX_MESSAGE, Reason, Request,
    Response, SaveState, Table,
};
#[cfg(feature = "half-recovery")]
use dygma_split_link::maintenance::DefyMaintenance;

struct Link<'a> {
    io: &'a Io,
    next: u16,
    events: Vec<Event>,
}

impl<'a> Link<'a> {
    fn new(io: &'a Io) -> Self {
        Self {
            io,
            next: 1,
            events: Vec::new(),
        }
    }

    fn raw(&mut self, poll: &mut dyn FnMut(), message: &[u8]) -> (u16, Vec<u8>) {
        let id = self.next;
        self.next += 1;
        for frame in protocol::frames(id, false, message) {
            self.io.send(0x01, &frame);
            poll();
        }
        let mut assembler = Assembler::<MAX_MESSAGE>::default();
        for _ in 0..64 {
            poll();
            while let Some(frame) = self.io.recv(0x82) {
                if let Some(message) = assembler.push(&frame).unwrap() {
                    if message.event {
                        self.events.push(protocol::decode(message.bytes).unwrap());
                    } else {
                        return (message.id, message.bytes.to_vec());
                    }
                }
            }
        }
        panic!("no reply to request {id}");
    }

    /// Collects the events the device sends without a request.
    fn listen(&mut self, poll: &mut dyn FnMut()) {
        let mut assembler = Assembler::<MAX_MESSAGE>::default();
        for _ in 0..8 {
            poll();
            while let Some(frame) = self.io.recv(0x82) {
                if let Some(message) = assembler.push(&frame).unwrap() {
                    assert!(message.event);
                    self.events.push(protocol::decode(message.bytes).unwrap());
                }
            }
        }
    }

    fn ask(&mut self, poll: &mut dyn FnMut(), request: &Request<'_>) -> Vec<u8> {
        let mut buf = [0u8; MAX_MESSAGE];
        let message = protocol::encode(request, &mut buf).unwrap().to_vec();
        let (id, reply) = self.raw(poll, &message);
        assert_eq!(id, self.next - 1);
        reply
    }
}

fn response(bytes: &[u8]) -> Response<'_> {
    protocol::decode(bytes).unwrap()
}

#[test]
fn describe_reports_the_model_shape() {
    session(|io, _, poll| {
        let mut link = Link::new(io);
        let reply = link.ask(poll, &Request::Describe);
        let Response::Description(d) = response(&reply) else {
            panic!("{:?}", response(&reply));
        };
        assert_eq!(d.protocol, protocol::VERSION);
        assert_eq!(
            (d.vendor, d.model, d.board, d.version),
            ("dygma", "defy", "neuron-wireless", keyboards::VERSION)
        );
        assert_eq!((d.rows, d.columns, d.layers), (5, 16, 10));
        assert_eq!(d.tables, [1600, 1548, 578, 2048, 64, 1780]);
        assert_eq!(d.layer_name_bytes, 12);
        assert_eq!(
            usize::from(d.scalars),
            keyboard_settings::SCHEMA.fields().len()
        );
    });
}

#[test]
fn table_writes_read_back_by_offset_and_whole_table() {
    session(|io, _, poll| {
        let mut link = Link::new(io);
        let keys: Vec<u16> = (0..224).map(|i| 4 + i % 40).collect();
        let bytes: Vec<u8> = keys.iter().flat_map(|k| k.to_le_bytes()).collect();
        let reply = link.ask(
            poll,
            &Request::WriteTable {
                table: Table::Keys,
                offset: 160,
                data: &bytes,
            },
        );
        assert_eq!(response(&reply), Response::Done);
        let reply = link.ask(
            poll,
            &Request::ReadTable {
                table: Table::Keys,
                offset: 160,
                len: bytes.len() as u16,
            },
        );
        assert_eq!(response(&reply), Response::Table(&bytes));
        let whole = request(io, poll, "keymap.custom\n");
        let text = String::from_utf8(whole).unwrap();
        let values: Vec<u16> = text
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        assert_eq!(&values[80..80 + keys.len()], &keys[..]);
        let macros: Vec<u8> = (0..448).map(|i| (i * 7) as u8).collect();
        let reply = link.ask(
            poll,
            &Request::WriteTable {
                table: Table::Macros,
                offset: 1600,
                data: &macros,
            },
        );
        assert_eq!(response(&reply), Response::Done);
        let reply = link.ask(
            poll,
            &Request::ReadTable {
                table: Table::Macros,
                offset: 1600,
                len: 448,
            },
        );
        assert_eq!(response(&reply), Response::Table(&macros));
    });
}

#[test]
fn out_of_range_and_malformed_requests_are_rejected() {
    session(|io, _, poll| {
        let mut link = Link::new(io);
        let rejected = |r: Vec<u8>| response(&r) == Response::Rejected(Reason::OutOfRange);
        assert!(rejected(link.ask(
            poll,
            &Request::ReadTable {
                table: Table::Palette,
                offset: 60,
                len: 8,
            },
        )));
        assert!(rejected(link.ask(
            poll,
            &Request::ReadTable {
                table: Table::Keys,
                offset: 1,
                len: 2,
            },
        )));
        assert!(rejected(link.ask(
            poll,
            &Request::ReadTable {
                table: Table::Macros,
                offset: 0,
                len: 449,
            },
        )));
        assert!(rejected(link.ask(poll, &Request::ReadScalar { index: 35 })));
        assert!(rejected(link.ask(poll, &Request::WriteMode { mode: 11 })));
        assert!(rejected(
            link.ask(poll, &Request::MoveToLayer { layer: 12 })
        ));
        let (_, reply) = link.raw(poll, &[0xfe, 0xff, 0xff]);
        assert_eq!(response(&reply), Response::Rejected(Reason::Malformed));
    });
}

#[test]
fn scalars_and_layer_names_round_trip() {
    session(|io, _, poll| {
        let mut link = Link::new(io);
        let reply = link.ask(poll, &Request::ScalarInfo { index: 0 });
        assert_eq!(
            response(&reply),
            Response::ScalarInfo {
                name: "chords.window_ms",
                min: 5,
                max: 500,
            }
        );
        let reply = link.ask(poll, &Request::WriteScalar { index: 0, value: 4 });
        assert_eq!(response(&reply), Response::Rejected(Reason::OutOfRange));
        let reply = link.ask(
            poll,
            &Request::WriteScalar {
                index: 0,
                value: 77,
            },
        );
        assert_eq!(response(&reply), Response::Done);
        assert_eq!(request(io, poll, "chords.window_ms\n"), b"77 ");
        request(io, poll, "chords.window_ms 99\n");
        let reply = link.ask(poll, &Request::ReadScalar { index: 0 });
        assert_eq!(response(&reply), Response::Scalar(99));
        let reply = link.ask(
            poll,
            &Request::WriteLayerName {
                layer: 3,
                name: "Numbers",
            },
        );
        assert_eq!(response(&reply), Response::Done);
        let reply = link.ask(poll, &Request::ReadLayerName { layer: 3 });
        assert_eq!(response(&reply), Response::LayerName("Numbers"));
    });
}

#[test]
fn layer_moves_push_events_and_save_and_loader_report_their_state() {
    session(|io, _, poll| {
        let mut link = Link::new(io);
        let reply = link.ask(poll, &Request::MoveToLayer { layer: 2 });
        assert_eq!(response(&reply), Response::Done);
        let reply = link.ask(poll, &Request::Layers);
        assert_eq!(response(&reply), Response::Layers { active: 4, top: 2 });
        assert!(link.events.contains(&Event::Layer(2)), "{:?}", link.events);
        let reply = link.ask(poll, &Request::Save);
        assert_eq!(response(&reply), Response::Save(SaveState::Disabled));
        let reply = link.ask(poll, &Request::Loader(LoaderStep::Confirm));
        assert_eq!(response(&reply), Response::Loader(LoaderState::Unavailable));
    });
}

#[test]
fn held_keys_are_reported_only_while_watched() {
    session(|io, events, poll| {
        let mut link = Link::new(io);
        let keys = |link: &Link| -> Vec<[u8; protocol::KEY_BYTES]> {
            link.events
                .iter()
                .filter_map(|e| match e {
                    Event::Keys(keys) => Some(*keys),
                    _ => None,
                })
                .collect()
        };
        events.scan_rows([1, 0, 0, 0, 0], &mut || {});
        events.scan_rows([0; 5], &mut || {});
        link.listen(poll);
        assert!(keys(&link).is_empty());

        let reply = link.ask(poll, &Request::WatchKeys { on: true });
        assert_eq!(response(&reply), Response::Done);
        link.listen(poll);
        assert_eq!(keys(&link), [[0; 16]]);

        // Position 17 is row 1 column 1 and position 79 the last thumb key.
        events.scan_rows([0, 2, 0, 0, 0x8000], &mut || {});
        link.listen(poll);
        let mut held = [0; 16];
        held[2] = 2;
        held[9] = 0x80;
        assert_eq!(keys(&link)[1..], [held]);

        // Changes between reads collapse into the latest state.
        events.scan_rows([0; 5], &mut || {});
        events.scan_rows([4, 0, 0, 0, 0], &mut || {});
        events.scan_rows([0; 5], &mut || {});
        link.listen(poll);
        assert_eq!(keys(&link)[2..], [[0; 16]]);

        link.ask(poll, &Request::WatchKeys { on: false });
        events.scan_rows([1, 0, 0, 0, 0], &mut || {});
        events.scan_rows([0; 5], &mut || {});
        link.listen(poll);
        assert_eq!(keys(&link).len(), 3);
    });
}

#[test]
fn client_backup_and_restore_round_trip_the_whole_model() {
    use config_client::model::{read_model, record, write_model};
    use keyboard_settings::Model;
    session(|io, _, poll| {
        let mut client = config_client::Client::new(Sim {
            io,
            poll: &mut *poll,
        });
        let mut model = Model::default();
        model.set_multi_actions(0, &[8, 224, 1, 1, 1, 1]).unwrap();
        let keys: Vec<u16> = (0..800u16)
            .map(|i| if i % 13 == 0 { 53980 } else { 4 + i % 50 })
            .collect();
        model.set_keys(0, &keys).unwrap();
        model.set_macros(0, &[1, 2, 3, 4, 5]).unwrap();
        model.set_palette(0, &[9; 64]).unwrap();
        model
            .set(keyboard_settings::Field::AutoShiftEnabled, 1)
            .unwrap();
        model.set_mode(2).unwrap();
        model.set_layer_name(4, "Symbols").unwrap();
        while model.remap_step() {}
        write_model(&mut client, &model).unwrap();
        let back = read_model(&mut client).unwrap();
        let expected = record(&model).unwrap();
        assert_eq!(record(&back).unwrap(), expected);
        client
            .call(&Request::Snapshot, |r| match r {
                Response::Snapshot { checksum, len, .. } => {
                    assert_eq!(usize::from(len), expected.len());
                    assert_eq!(checksum, settings_store::crc32(&expected));
                    Some(())
                }
                _ => None,
            })
            .unwrap();
        client
            .call(&Request::ReadRecord, |r| {
                assert_eq!(
                    r,
                    Response::Record {
                        offset: 0,
                        total: expected.len() as u16,
                        data: &expected
                    }
                );
                Some(())
            })
            .unwrap();
        drop(client);
        let text = String::from_utf8(request(io, poll, "keymap.custom\n")).unwrap();
        let first: Vec<u16> = text
            .split_whitespace()
            .take(3)
            .map(|v| v.parse().unwrap())
            .collect();
        assert_eq!(first, &keys[..3]);
    });
}

#[cfg(feature = "half-probe")]
#[test]
fn half_loader_diagnostic_only_returns_cached_data() {
    use crate::{Events, MockDriver, Usb, configure, drain};
    use dygma_half_loader::survey::SIZE;
    let request = Request::Diagnostics(protocol::Diagnostic::HalfLoaders);
    session(|io, _, poll| {
        let bytes = Link::new(io).ask(poll, &request);
        assert_eq!(response(&bytes), Response::Rejected(Reason::Unsupported));
    });
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::new([1, 2], &events, &io);
    let report: [u8; SIZE] = core::array::from_fn(|i| i as u8);
    device.platform.half_report = Some(report);
    let mut usb = std::pin::pin!(device.run(driver));
    let mut poll = || drain(usb.as_mut());
    configure(&io, &mut poll);
    let mut link = Link::new(&io);
    for _ in 0..2 {
        let bytes = link.ask(&mut poll, &request);
        assert_eq!(response(&bytes), Response::Table(&report));
    }
}

#[test]
fn battery_events_are_opt_in_and_coalesce_across_both_halves() {
    session(|io, events, poll| {
        let mut link = Link::new(io);
        let mut t = dygma_split_link::wired::Telemetry::new();
        t.left.connected = true;
        t.left.level = Some(55);
        events.set_telemetry(t);
        link.listen(poll);
        assert!(link.events.is_empty());
        assert_eq!(
            response(&link.ask(poll, &Request::WatchBattery { on: true })),
            Response::Done
        );
        events.set_telemetry(t);
        link.listen(poll);
        assert!(link.events.is_empty());
        t.left.level = Some(54);
        events.set_telemetry(t);
        t.right.connected = true;
        t.right.level = Some(80);
        events.set_telemetry(t);
        link.listen(poll);
        let [Event::Battery([left, right])] = link.events.as_slice() else {
            panic!("{:?}", link.events)
        };
        assert_eq!((left.level, right.level), (Some(54), Some(80)));
        link.events.clear();
        t.left.version = Some(22);
        events.set_telemetry(t);
        link.listen(poll);
        assert!(link.events.is_empty());
        t.right.status = Some(1);
        events.set_telemetry(t);
        link.listen(poll);
        assert!(matches!(link.events.as_slice(), [Event::Battery([_,r])] if r.status==Some(1)));
        link.events.clear();
        t.right = Default::default();
        events.set_telemetry(t);
        link.listen(poll);
        assert!(
            matches!(link.events.as_slice(), [Event::Battery([_,r])] if !r.connected && r.level.is_none())
        );
        link.events.clear();
        link.ask(poll, &Request::WatchBattery { on: false });
        t.left.level = Some(53);
        events.set_telemetry(t);
        link.listen(poll);
        assert!(link.events.is_empty());
    });
}

#[test]
fn no_maintenance_on_an_unsupported_controller() {
    use protocol::Maintenance::*;
    session(|io, _, poll| {
        let mut link = Link::new(io);
        for action in [
            RestartController,
            RestartHalves,
            Removed4,
            Removed8,
            LeftRecovery(LoaderStep::Arm),
            RightRecovery(LoaderStep::Arm),
        ] {
            let reply = link.ask(poll, &Request::Maintenance(action));
            assert_eq!(response(&reply), Response::Rejected(Reason::Unsupported));
        }
    });
}

#[cfg(feature = "half-recovery")]
#[test]
fn controller_only_service_rejects_scanner_operations_without_arming_a_key() {
    use crate::{
        configure,
        support::{MockDriver, drain},
    };
    use dygma_neuron_wireless::{Events, Neuron, Platform};
    use protocol::{LoaderStep::*, Maintenance::*};
    struct Runtime;
    impl Platform for Runtime {
        fn identity(&self) -> usb_composite::Identity {
            Neuron::default().identity()
        }
        fn loader_available(&self) -> bool {
            true
        }
        fn maintenance(&self) -> Option<usb_composite::service::Policy> {
            Some(dygma_split_link::maintenance::policy::<false>())
        }
        fn prepare(&mut self, config: &mut keyboard_settings::Configuration) {
            config.save_state = keyboard_settings::SaveState::Loaded;
        }
    }
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = usb_composite::Usb::with_platform([1, 2], &events, &io, Runtime);
    let mut usb = std::pin::pin!(device.run(driver));
    let mut poll = || drain(usb.as_mut());
    configure(&io, &mut poll);
    let mut link = Link::new(&io);
    use dygma_split_link::wired::Port;
    let bridge = dygma_neuron_wireless::bridge::Bridge::new(&events);
    bridge.tick(0, [true; 2]);
    crate::typing::connect(&bridge, Port::Two, 0);
    crate::typing::connect(&bridge, Port::One, 0);
    for step in [Arm, Status, Confirm] {
        for action in [LeftRecovery(step), RightRecovery(step), UpdateHalves(step)] {
            let reply = link.ask(&mut poll, &Request::Maintenance(action));
            assert_eq!(response(&reply), Response::Rejected(Reason::Unsupported));
        }
    }
    assert_eq!(events.maintenance.recovery_requested(), None);
    for (step, expected) in [
        (Status, LoaderState::KeyRequired),
        (Arm, LoaderState::Waiting),
    ] {
        let reply = link.ask(&mut poll, &Request::Loader(step));
        assert_eq!(response(&reply), Response::Loader(expected));
    }
    crate::typing::send(
        &bridge,
        Port::Two,
        1,
        dygma_protocol::HAS_KEYS,
        &[&[1, 0, 0, 0, 0], &[0; 5]],
    );
    let reply = link.ask(&mut poll, &Request::Loader(Status));
    assert_eq!(response(&reply), Response::Loader(LoaderState::Confirmed));
}

#[cfg(feature = "half-recovery")]
#[test]
fn maintenance_waits_for_the_reply_and_keeps_recovery_separate_from_n2() {
    use crate::{
        configure,
        support::{MockDriver, drain},
    };
    use dygma_neuron_wireless::{Events, Neuron, Platform};
    use dygma_split_link::wired::Port;
    use protocol::{LoaderStep::*, Maintenance::*};
    use std::{cell::Cell, future::poll_fn, task::Poll};

    struct Board<'a>(&'a Cell<bool>);
    impl Platform for Board<'_> {
        fn identity(&self) -> usb_composite::Identity {
            Neuron::default().identity()
        }
        fn loader_available(&self) -> bool {
            true
        }
        fn prepare(&mut self, config: &mut keyboard_settings::Configuration) {
            config.save_state = keyboard_settings::SaveState::Loaded;
        }
        fn maintenance(&self) -> Option<usb_composite::service::Policy> {
            Some(dygma_split_link::maintenance::policy::<true>())
        }
        async fn drain_reply(&self) {
            poll_fn(|_| {
                if self.0.get() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await
        }
        async fn enter_loader(&mut self) {
            panic!("entered N2")
        }
        fn now_ms(&self) -> u64 {
            100
        }
    }
    use dygma_protocol::Side;
    for (action, left_missing) in [
        (RestartController, false),
        (RestartHalves, false),
        (RightRecovery(Confirm), false),
        (LeftRecovery(Confirm), false),
        (UpdateHalves(Confirm), false),
        (UpdateHalves(Confirm), true),
    ] {
        let driver = MockDriver::default();
        let io = driver.io();
        let events = Events::new();
        let sent = Cell::new(false);
        let mut device = usb_composite::Usb::with_platform([1, 2], &events, &io, Board(&sent));
        let mut usb = std::pin::pin!(async {
            device.run(driver).await;
            std::future::pending::<()>().await;
        });
        let mut poll = || drain(usb.as_mut());
        configure(&io, &mut poll);
        let mut link = Link::new(&io);
        if action == RestartController {
            use crate::typing::{connect, send};
            use dygma_neuron_wireless::bridge::Bridge;
            use dygma_protocol::HAS_KEYS;
            let bridge = Bridge::new(&events);
            bridge.tick(100, [true; 2]);
            connect(&bridge, Port::Two, 100);
            connect(&bridge, Port::One, 100);
            assert_eq!(bridge.connected(Port::Two), Some(Side::Left));
            assert_eq!(bridge.connected(Port::One), Some(Side::Right));
            for (ms, port, recovery) in [
                (101, Port::One, Some(Side::Left)),
                (103, Port::Two, Some(Side::Right)),
                (105, Port::Two, None),
            ] {
                let mut check = |step, state| {
                    let request = match recovery {
                        Some(Side::Left) => Request::Maintenance(LeftRecovery(step)),
                        Some(Side::Right) => Request::Maintenance(RightRecovery(step)),
                        None => Request::Loader(step),
                    };
                    assert_eq!(
                        response(&link.ask(&mut poll, &request)),
                        Response::Loader(state),
                        "{request:?} on {port:?}"
                    );
                };
                check(Status, LoaderState::KeyRequired);
                check(Arm, LoaderState::Waiting);
                check(Arm, LoaderState::Unavailable);
                check(Status, LoaderState::KeyRequired);
                check(Arm, LoaderState::Waiting);
                send(&bridge, port, ms, HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
                check(Status, LoaderState::Confirmed);
                check(Arm, LoaderState::Unavailable);
                check(Status, LoaderState::KeyRequired);
                send(&bridge, port, ms + 1, HAS_KEYS, &[&[0; 5]]);
            }
        }
        for removed in [Removed4, Removed5, Removed6, Removed7, Removed8] {
            assert_eq!(
                response(&link.ask(&mut poll, &Request::Maintenance(removed))),
                Response::Rejected(Reason::Unsupported)
            );
        }
        let mut ask = |request| {
            response(&link.ask(&mut poll, &request)) == Response::Loader(LoaderState::Entering)
        };
        assert!(!ask(Request::Maintenance(RightRecovery(Confirm))));
        if action == RightRecovery(Confirm) {
            let sample =
                |mut row: u16, time| events.boot_key.sample(Some(Port::One), &mut row, || time);
            sample(0, 100);
            assert!(!ask(Request::Loader(Arm)));
            sample(1, 101);
            assert!(!ask(Request::Maintenance(RightRecovery(Confirm))));
            events.boot_key.cancel();
            sample(0, 101);
            assert!(!ask(Request::Maintenance(RightRecovery(Arm))));
            sample(1, 102);
            assert!(!ask(Request::Loader(Confirm)));
        }
        if left_missing {
            let sample = |mut row: u16, time| {
                let key = &events.maintenance.alternate_key;
                key.sample_mask(Some(Port::Two), &mut row, 1 << 15, || time);
            };
            sample(0, 100);
            assert!(!ask(Request::Maintenance(UpdateHalves(Arm))));
            sample(0x8000, 101);
            assert!(!ask(Request::Maintenance(LeftRecovery(Confirm))));
            assert!(!ask(Request::Loader(Confirm)));
        } else if action == UpdateHalves(Confirm) {
            let sample =
                |mut row: u16, time| events.boot_key.sample(Some(Port::One), &mut row, || time);
            sample(0, 100);
            assert!(!ask(Request::Maintenance(RightRecovery(Arm))));
            sample(1, 101);
            assert!(!ask(Request::Maintenance(UpdateHalves(Confirm))));
            events.boot_key.cancel();
            sample(0, 102);
            assert!(!ask(Request::Maintenance(UpdateHalves(Arm))));
            sample(1, 103);
            assert!(!ask(Request::Maintenance(LeftRecovery(Confirm))));
            assert!(!ask(Request::Maintenance(RightRecovery(Confirm))));
            assert!(!ask(Request::Loader(Confirm)));
        }
        if action == LeftRecovery(Confirm) {
            let sample = |mut row: u16, port, time| {
                events
                    .maintenance
                    .alternate_key
                    .sample_mask(port, &mut row, 1 << 15, || time);
                row
            };
            let port = Some(Port::Two);
            sample(0, port, 100);
            assert!(!ask(Request::Maintenance(LeftRecovery(Arm))));
            assert_eq!(sample(1, port, 101), 1);
            assert!(!ask(Request::Maintenance(LeftRecovery(Confirm))));
            assert!(!ask(Request::Maintenance(LeftRecovery(Arm))));
            assert_eq!(sample(0x8000, port, 102), 0);
            sample(0, None, 103);
            assert!(!ask(Request::Maintenance(LeftRecovery(Confirm))));
            sample(0, port, 104);
            assert!(!ask(Request::Maintenance(LeftRecovery(Arm))));
            assert_eq!(sample(0x8001, port, 105), 1);
            assert!(!ask(Request::Maintenance(RightRecovery(Confirm))));
            assert!(!ask(Request::Loader(Confirm)));
        }
        let reply = link.ask(&mut poll, &Request::Maintenance(action));
        let recovery = match action {
            LeftRecovery(_) => Some(dygma_protocol::Recovery::Half(Side::Left)),
            RightRecovery(_) => Some(dygma_protocol::Recovery::Half(Side::Right)),
            UpdateHalves(_) => Some(dygma_protocol::Recovery::Update),
            _ => None,
        };
        assert_eq!(
            response(&reply),
            if recovery.is_some() {
                Response::Loader(LoaderState::Entering)
            } else {
                Response::Done
            }
        );
        assert!(io.pullup());
        assert!(!events.maintenance.take_half_restart());
        assert_eq!(events.maintenance.recovery_requested(), None);
        #[cfg(feature = "radio-trial")]
        assert!(!events.maintenance.bluetooth_requested());
        sent.set(true);
        poll();
        #[cfg(feature = "radio-trial")]
        assert!(!events.maintenance.bluetooth_requested());
        assert_eq!(io.pullup(), action == RestartHalves);
        assert_eq!(
            events.maintenance.take_half_restart(),
            action == RestartHalves
        );
        assert!(!events.maintenance.take_half_restart());
        assert_eq!(events.maintenance.recovery_requested(), recovery);
        if action == RestartHalves {
            assert!(matches!(
                response(&link.ask(&mut poll, &Request::Describe)),
                Response::Description(_)
            ));
        }
    }
}

#[cfg(feature = "n2-reboot")]
#[test]
fn only_a_fresh_wired_flash_key_enters_the_controller_loader() {
    use crate::{
        configure,
        support::{MockDriver, drain},
        typing::{connect, send},
    };
    use dygma_neuron_wireless::{Events, Neuron, Platform, bridge::Bridge};
    use dygma_protocol::HAS_KEYS;
    use dygma_split_link::wired::Port;
    use std::cell::Cell;

    struct Board<'a>(&'a Cell<usize>);
    impl Platform for Board<'_> {
        fn identity(&self) -> usb_composite::Identity {
            Neuron::default().identity()
        }
        fn loader_available(&self) -> bool {
            true
        }
        async fn enter_loader(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let entries = Cell::new(0);
    let mut device = usb_composite::Usb::with_platform([1, 2], &events, &io, Board(&entries));
    let mut usb = std::pin::pin!(device.run(driver));
    let mut poll = || drain(usb.as_mut());
    configure(&io, &mut poll);
    let mut link = Link::new(&io);
    let bridge = Bridge::new(&events);
    bridge.tick(100, [true; 2]);
    connect(&bridge, Port::One, 100);
    let code = hid_reports::names::BOOTLOADER.to_le_bytes();
    for offset in [0, 30] {
        let reply = link.ask(
            &mut poll,
            &Request::WriteTable {
                table: Table::Keys,
                offset,
                data: &code,
            },
        );
        assert_eq!(response(&reply), Response::Done);
    }
    events.scan_rows([1, 0, 0, 0, 0], &mut || {});
    events.scan_rows([0; 5], &mut || {});
    poll();
    assert_eq!(entries.get(), 0);
    for (ms, bits, expected) in [(101, 1, 1), (102, 1, 1), (103, 0, 1), (104, 1, 2)] {
        send(&bridge, Port::One, ms, HAS_KEYS, &[&[bits, 0, 0, 0, 0]]);
        poll();
        assert_eq!(entries.get(), expected, "scan {ms}");
    }
    events.rescan.set(true);
    bridge.tick(105, [true; 2]);
    poll();
    assert_eq!(entries.get(), 2);
    send(&bridge, Port::One, 106, HAS_KEYS, &[&[0; 5]]);
    send(&bridge, Port::One, 107, HAS_KEYS, &[&[1, 0, 0, 0, 0]]);
    events.set_configured(false);
    poll();
    events.set_configured(true);
    poll();
    assert_eq!(entries.get(), 2);
}

#[cfg(all(feature = "radio-trial", feature = "n2-reboot"))]
#[test]
fn cabled_bluetooth_works_without_battery_readings_and_yields_to_recovery() {
    use crate::{
        configure,
        support::{MockDriver, drain},
        typing::{connect, send},
    };
    use dygma_neuron_wireless::{Events, Neuron, Platform, bridge::Bridge};
    use dygma_protocol::HAS_KEYS;
    use dygma_split_link::wired::Port;

    struct Board;
    impl Platform for Board {
        fn identity(&self) -> usb_composite::Identity {
            Neuron::default().identity()
        }
        fn prepare(&mut self, config: &mut keyboard_settings::Configuration) {
            config.save_state = keyboard_settings::SaveState::Loaded;
            config
                .model_mut()
                .set_keys(0, &[hid_reports::names::BLUETOOTH_KEYS[3]; 2])
                .unwrap();
        }
        fn maintenance(&self) -> Option<usb_composite::service::Policy> {
            Some(dygma_split_link::maintenance::policy::<true>())
        }
        fn loader_available(&self) -> bool {
            true
        }
        fn now_ms(&self) -> u64 {
            100
        }
    }
    for (edited, blocked) in [(false, false), (true, false), (false, true), (true, true)] {
        let driver = MockDriver::default();
        let io = driver.io();
        let events = Events::new();
        let mut device = usb_composite::Usb::with_platform([1, 2], &events, &io, Board);
        let mut usb = std::pin::pin!(async {
            device.run(driver).await;
            std::future::pending::<()>().await
        });
        let mut poll = || drain(usb.as_mut());
        configure(&io, &mut poll);
        let bridge = Bridge::new(&events);
        bridge.tick(100, [true; 2]);
        connect(&bridge, Port::Two, 100);
        let tap = |ms, bits| {
            send(&bridge, Port::Two, ms, HAS_KEYS, &[&[bits, 0, 0, 0, 0]]);
            send(&bridge, Port::Two, ms + 1, HAS_KEYS, &[&[0; 5]]);
        };
        tap(101, 1);
        poll();
        assert!(!events.maintenance.bluetooth_requested());
        connect(&bridge, Port::One, 104);
        for port in [Port::One, Port::Two] {
            for command in [40, 41] {
                send(
                    &bridge,
                    port,
                    104,
                    command,
                    &[&[dygma_protocol::BATTERY_UNAVAILABLE]],
                );
            }
        }
        let links = events.inputs.borrow().telemetry();
        for half in [links.left, links.right] {
            assert!(half.wired());
            assert_eq!((half.level, half.millivolts), (None, 0));
        }
        events.scan_rows([1, 0, 0, 0, 0], &mut || {});
        events.scan_rows([0; 5], &mut || {});
        poll();
        assert!(!events.maintenance.bluetooth_requested());
        assert!(events.boot_key.arm(100));
        tap(105, 2);
        poll();
        assert!(!events.maintenance.bluetooth_requested());
        tap(108, 1);
        poll();
        assert!(events.boot_key.confirm(110));
        assert!(!events.maintenance.bluetooth_requested());
        if edited {
            let mut link = Link::new(&io);
            assert_eq!(
                response(&link.ask(
                    &mut poll,
                    &Request::WriteLayerName {
                        layer: 0,
                        name: "Changed"
                    }
                )),
                Response::Done
            );
        }
        if blocked {
            let mut link = Link::new(&io);
            let reply = link.ask(&mut poll, &Request::WatchKeys { on: true });
            assert_eq!(response(&reply), Response::Done);
            link.listen(&mut poll);
            io.limit_in(0x82, 0);
            tap(112, 4);
            poll();
            assert!(io.recv(0x82).is_none());
        }
        tap(115, 1);
        poll();
        assert_eq!(events.maintenance.bluetooth_action.get(), 3);
        assert_eq!(events.maintenance.bluetooth_requested(), !edited);
        assert_eq!(io.pullup(), edited);
    }
}
