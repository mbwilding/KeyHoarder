//! Test helper: the short command lines the tests were written with, sent as HID configuration
//! requests. Replies use the same number format so assertions stay readable.

use crate::support::Io;
use config_client::{Client, Transport};
use config_protocol::{
    self as protocol, Assembler, Event, MAX_MESSAGE, REPORT, Request, Response, Table,
};
use keyboard_settings::Model;
use std::{cell::RefCell, fmt::Write, time::Duration};

struct Sim<'a, 'p> {
    io: &'a Io,
    poll: &'p mut dyn FnMut(),
}

impl Transport for Sim<'_, '_> {
    fn write(&mut self, frame: &[u8; REPORT]) -> std::io::Result<()> {
        self.io.send(0x01, frame);
        (self.poll)();
        Ok(())
    }

    fn read(&mut self, _: Duration) -> std::io::Result<Option<[u8; REPORT]>> {
        for _ in 0..8 {
            if let Some(frame) = self.io.recv(0x82) {
                return Ok(Some(frame.try_into().unwrap()));
            }
            (self.poll)();
        }
        Ok(None)
    }
}

fn numbers(values: impl IntoIterator<Item = u16>) -> Vec<u8> {
    let mut out = String::new();
    for value in values {
        write!(out, "{value} ").unwrap();
    }
    out.into_bytes()
}

fn table(name: &str) -> Option<(Table, bool)> {
    Some(match name {
        "keymap.custom" => (Table::Keys, true),
        "multiactions.map" => (Table::MultiActions, true),
        "combos.map" => (Table::Combos, true),
        "macros.map" => (Table::Macros, false),
        "palette" => (Table::Palette, false),
        "colormap.map" => (Table::Colors, false),
        _ => return None,
    })
}

const LENGTHS: [usize; 6] = [1600, 1548, 578, 2048, 64, 1780];

pub fn scalar(name: &str) -> Option<u16> {
    (0..Model::scalar_count())
        .find(|&i| Model::scalar_info(i).is_some_and(|(n, _, _)| n == name))
        .map(|i| i as u16)
}

thread_local! {
    static PENDING: RefCell<Incoming> = RefCell::default();
}

/// Forgets events a previous session left behind.
pub fn clear_events() {
    PENDING.take();
}

/// Runs one command line over HID and returns the reply text without a terminator. Events
/// that arrive meanwhile stay queued for [`incoming`].
pub fn request(io: &Io, poll: &mut dyn FnMut(), line: &str) -> Vec<u8> {
    let mut client = Client::new(Sim { io, poll });
    let reply = run(&mut client, line);
    PENDING.with_borrow_mut(|pending| pending.events.append(&mut client.events));
    reply
}

fn run(client: &mut Client<Sim<'_, '_>>, line: &str) -> Vec<u8> {
    let line = line.trim_end_matches('\n');
    let mut parts = line.split_whitespace();
    let Some(name) = parts.next() else {
        return Vec::new();
    };
    let rest: Vec<&str> = parts.collect();
    let args: Vec<u16> = rest.iter().filter_map(|a| a.parse().ok()).collect();
    let ok = |done: Result<(), config_client::Error>| -> Vec<u8> {
        match done {
            Ok(()) => Vec::new(),
            Err(_) => b"false ".to_vec(),
        }
    };
    let done = |r: Response<'_>| (r == Response::Done).then_some(());
    if let Some((table, words)) = table(name) {
        let len = LENGTHS[table as usize];
        if args.is_empty() {
            let data = client.read_table(table, len).unwrap();
            return if words {
                numbers(
                    data.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|w| u16::from_le_bytes(*w)),
                )
            } else {
                numbers(data.iter().map(|&b| u16::from(b)))
            };
        }
        let mut data: Vec<u8> = if words {
            args.iter().flat_map(|v| v.to_le_bytes()).collect()
        } else {
            args.iter().map(|&v| v as u8).collect()
        };
        if table == Table::Combos {
            let current = client.read_table(table, len).unwrap();
            let mut combos: Vec<u16> = current
                .as_chunks::<2>()
                .0
                .iter()
                .map(|w| u16::from_le_bytes(*w))
                .collect();
            let combos: &mut [u16; 289] = combos.as_mut_slice().try_into().unwrap();
            keyboard_engine::combos::upload(combos, args[0], &args[1..]);
            data = combos.iter().flat_map(|v| v.to_le_bytes()).collect();
        }
        return ok(client.write_table(table, &data));
    }
    if let Some(index) = scalar(name) {
        return match args.as_slice() {
            [] => numbers([client
                .call(&Request::ReadScalar { index }, |r| match r {
                    Response::Scalar(v) => Some(v),
                    _ => None,
                })
                .unwrap()]),
            [value] => ok(client.write_scalar(index, *value)),
            _ => b"false ".to_vec(),
        };
    }
    let layers = |client: &mut Client<Sim<'_, '_>>| {
        client
            .call(&Request::Layers, |r| match r {
                Response::Layers { active, top } => Some((active, top)),
                _ => None,
            })
            .unwrap()
    };
    let layout = |client: &mut Client<Sim<'_, '_>>| {
        client
            .call(&Request::ReadLayout, |r| match r {
                Response::Layout {
                    only_custom,
                    default_layer,
                } => Some((only_custom, default_layer)),
                _ => None,
            })
            .unwrap()
    };
    match (name, args.as_slice()) {
        ("led.mode", []) if rest.is_empty() => numbers([u16::from(client.mode().unwrap())]),
        ("led.mode", []) => {
            let next = rest[0].starts_with('n');
            ok(client.call(&Request::StepMode { next }, |r| {
                matches!(r, Response::Mode(_)).then_some(())
            }))
        }
        ("led.mode", [mode]) => ok(client.write_mode(*mode as u8)),
        ("macros.memory", []) => numbers([2048]),
        ("macros.trigger", [id]) => ok(client.call(&Request::TriggerMacro { id: *id as u8 }, done)),
        ("layer.activate", [n]) => {
            ok(client.call(&Request::ActivateLayer { layer: *n as u8 }, done))
        }
        ("layer.deactivate", [n]) => {
            ok(client.call(&Request::DeactivateLayer { layer: *n as u8 }, done))
        }
        ("layer.moveTo", [n]) => ok(client.call(&Request::MoveToLayer { layer: *n as u8 }, done)),
        ("layer.isActive", [n]) => {
            let (active, _) = layers(client);
            if active & (1 << n) != 0 {
                b"true ".to_vec()
            } else {
                b"false ".to_vec()
            }
        }
        ("layer.state", []) => {
            let (active, _) = layers(client);
            numbers((0..32).map(|i| ((active >> i) & 1) as u16))
        }
        ("layer.state", values) => {
            let mask = values
                .iter()
                .enumerate()
                .fold(0u32, |acc, (i, &v)| acc | (u32::from(v != 0) << i));
            ok(client.call(&Request::SetLayers { mask }, done))
        }
        ("keymap.onlyCustom", []) => numbers([u16::from(layout(client).0)]),
        ("keymap.onlyCustom", [n]) => {
            let (_, default_layer) = layout(client);
            ok(client.call(
                &Request::WriteLayout {
                    only_custom: *n == 1,
                    default_layer,
                },
                done,
            ))
        }
        ("settings.defaultLayer", []) => numbers([u16::from(layout(client).1)]),
        ("settings.defaultLayer", [layer]) => {
            let (only_custom, _) = layout(client);
            ok(client.call(
                &Request::WriteLayout {
                    only_custom,
                    default_layer: *layer as u8,
                },
                done,
            ))
        }
        ("hardware.keyscanInterval", []) => numbers([u16::from(
            client
                .call(&Request::ReadKeyscan, |r| match r {
                    Response::Keyscan(v) => Some(v),
                    _ => None,
                })
                .unwrap(),
        )]),
        ("hardware.keyscanInterval", [v]) => {
            ok(client.call(&Request::WriteKeyscan { interval: *v as u8 }, done))
        }
        ("combos.state" | "autoshift.state" | "capsword.state", []) => {
            let kind = match name {
                "combos.state" => config_protocol::EngineState::Combos,
                "autoshift.state" => config_protocol::EngineState::AutoShift,
                _ => config_protocol::EngineState::CapsWord,
            };
            let data = client
                .call(&Request::State(kind), |r| match r {
                    Response::Table(data) => Some(data.to_vec()),
                    _ => None,
                })
                .unwrap();
            numbers(
                data.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|w| u16::from_le_bytes(*w)),
            )
        }
        ("hardware.sideLeft" | "hardware.sideRight", []) => {
            let sides = client
                .call(&Request::Telemetry, |r| match r {
                    Response::Telemetry(sides) => Some(sides),
                    _ => None,
                })
                .unwrap();
            numbers([sides[usize::from(name.ends_with("Right"))].device])
        }
        (side_name, []) if side_name.starts_with("wireless.battery.") => {
            if side_name.ends_with(".status") {
                let right = side_name.contains(".right.");
                client
                    .call(&Request::RefreshBattery { right }, done)
                    .unwrap();
            }
            let sides = client
                .call(&Request::Telemetry, |r| match r {
                    Response::Telemetry(sides) => Some(sides),
                    _ => None,
                })
                .unwrap();
            let side = if side_name.contains(".left.") {
                sides[0]
            } else {
                sides[1]
            };
            let value = if side_name.ends_with(".level") {
                side.level
            } else {
                side.status
            };
            numbers(value.map(u16::from))
        }
        _ => panic!(
            "no HID equivalent for `{name}` with {} arguments",
            args.len()
        ),
    }
}

/// Request IDs for frames posted without waiting, kept apart from the IDs [`request`] uses.
pub const QUERY: u16 = 0x7000;
pub const PARTIAL: u16 = 0x7001;

/// Writes a request's frames to the configuration OUT endpoint without polling.
pub fn post(io: &Io, id: u16, request: &Request<'_>) {
    let mut buf = [0; MAX_MESSAGE];
    let message = protocol::encode(request, &mut buf).unwrap();
    for frame in protocol::frames(id, false, message) {
        io.send(0x01, &frame);
    }
}

/// Posts a layer query under [`QUERY`].
pub fn query(io: &Io) {
    post(io, QUERY, &Request::Layers);
}

fn long_request() -> Vec<[u8; REPORT]> {
    protocol::frames(PARTIAL, false, &[0xfe; 100]).collect()
}

/// Sends only the first frame of a two frame request under [`PARTIAL`].
pub fn partial(io: &Io) {
    io.send(0x01, &long_request()[0]);
}

/// Sends the frames that complete [`partial`].
pub fn rest(io: &Io) {
    for frame in &long_request()[1..] {
        io.send(0x01, frame);
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Incoming {
    pub replies: Vec<u16>,
    pub events: Vec<Event>,
}

/// Drains the configuration IN endpoint into reply IDs and events.
pub fn incoming(io: &Io) -> Incoming {
    let mut assembler = Assembler::<MAX_MESSAGE>::default();
    let mut out = PENDING.take();
    while let Some(frame) = io.recv(0x82) {
        if let Some(message) = assembler.push(&frame).unwrap() {
            if message.event {
                out.events.push(protocol::decode(message.bytes).unwrap());
            } else {
                out.replies.push(message.id);
            }
        }
    }
    out
}

/// Drains the configuration IN endpoint and returns only the events.
pub fn config_events(io: &Io) -> Vec<Event> {
    let incoming = incoming(io);
    assert!(incoming.replies.is_empty(), "{incoming:?}");
    incoming.events
}

/// The frames of one request.
pub fn frames(id: u16, request: &Request<'_>) -> Vec<[u8; REPORT]> {
    let mut buf = [0; MAX_MESSAGE];
    let message = protocol::encode(request, &mut buf).unwrap();
    protocol::frames(id, false, message).collect()
}

/// The frames of one reply.
pub fn reply(id: u16, response: &Response<'_>) -> Vec<[u8; REPORT]> {
    let mut buf = [0; MAX_MESSAGE];
    let message = protocol::encode(response, &mut buf).unwrap();
    protocol::frames(id, false, message).collect()
}

/// Requests that write a whole table in the chunks the client uses.
pub fn table_writes(table: Table, data: &[u8]) -> Vec<Request<'_>> {
    data.chunks(protocol::MAX_CHUNK)
        .enumerate()
        .map(|(i, chunk)| Request::WriteTable {
            table,
            offset: (i * protocol::MAX_CHUNK) as u16,
            data: chunk,
        })
        .collect()
}

/// Requests that read a whole table and the replies they expect.
pub fn table_reads<'a>(table: Table, data: &'a [u8]) -> Vec<(Request<'static>, Response<'a>)> {
    data.chunks(protocol::MAX_CHUNK)
        .enumerate()
        .map(|(i, chunk)| {
            let request = Request::ReadTable {
                table,
                offset: (i * protocol::MAX_CHUNK) as u16,
                len: chunk.len() as u16,
            };
            (request, Response::Table(chunk))
        })
        .collect()
}

/// Posts every read under consecutive IDs from `first` and returns the reply frames in order.
pub fn post_reads(io: &Io, first: u16, reads: &[(Request<'_>, Response<'_>)]) -> Vec<[u8; REPORT]> {
    let mut out = Vec::new();
    for (i, (request, response)) in reads.iter().enumerate() {
        let id = first + i as u16;
        post(io, id, request);
        out.extend(reply(id, response));
    }
    out
}

/// Converts a table's command text to the bytes the configuration interface carries.
pub fn table_bytes(name: &str, values: &str) -> (Table, Vec<u8>) {
    let (table, words) = table(name).unwrap();
    let numbers = values.split_whitespace().map(|v| v.parse::<u16>().unwrap());
    let bytes = if words {
        numbers.flat_map(u16::to_le_bytes).collect()
    } else {
        numbers.map(|v| v as u8).collect()
    };
    (table, bytes)
}

/// Checks the next Layer Lens notification, which now arrives as a configuration event.
pub fn lens(io: &Io, kind: u8, value: u8) {
    let expected = if kind == 2 {
        Event::Layer(value)
    } else {
        Event::Lens { kind, value }
    };
    let mut incoming = incoming(io);
    assert!(!incoming.events.is_empty(), "missing {expected:?}");
    let next = incoming.events.remove(0);
    PENDING.set(incoming);
    assert_eq!(next, expected);
}

/// Asserts that no events are waiting, keeping any replies for [`incoming`].
pub fn no_events(io: &Io) {
    let mut incoming = incoming(io);
    assert_eq!(incoming.events, []);
    incoming.events.clear();
    PENDING.set(incoming);
}

/// Posts a write of `data` at the start of the macro table under [`QUERY`].
pub fn replace_macros(io: &Io, data: &[u8]) {
    let request = Request::WriteTable {
        table: Table::Macros,
        offset: 0,
        data,
    };
    post(io, QUERY, &request);
}
