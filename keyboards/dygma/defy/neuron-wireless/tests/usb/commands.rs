//! Test helper: the short command lines the tests were written with, sent as HID configuration
//! requests. Replies use the same number format so assertions stay readable.

use crate::support::Io;
use config_client::{Client, Transport};
use config_protocol::{REPORT, Request, Response, Table};
use focus_protocol::Model;
use std::{fmt::Write, time::Duration};

struct Sim<'a, 'p> {
    io: &'a Io,
    poll: &'p mut dyn FnMut(),
}

impl Transport for Sim<'_, '_> {
    fn write(&mut self, frame: &[u8; REPORT]) -> std::io::Result<()> {
        self.io.send(0x02, frame);
        (self.poll)();
        Ok(())
    }

    fn read(&mut self, _: Duration) -> std::io::Result<Option<[u8; REPORT]>> {
        for _ in 0..8 {
            if let Some(frame) = self.io.recv(0x84) {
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
        "superkeys.map" => (Table::Superkeys, true),
        "combos.map" => (Table::Combos, true),
        "macros.map" => (Table::Macros, false),
        "palette" => (Table::Palette, false),
        "colormap.map" => (Table::Colors, false),
        _ => return None,
    })
}

const LENGTHS: [usize; 6] = [1600, 1548, 578, 2048, 64, 1780];

fn scalar(name: &str) -> Option<u16> {
    (0..Model::scalar_count())
        .find(|&i| Model::scalar_info(i).is_some_and(|(n, _, _)| n == name))
        .map(|i| i as u16)
}

/// Runs one command line over HID and returns the reply text without a terminator.
pub fn request(io: &Io, poll: &mut dyn FnMut(), line: &str) -> Vec<u8> {
    let mut client = Client::new(Sim { io, poll });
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
            let (active, _) = layers(&mut client);
            if active & (1 << n) != 0 {
                b"true ".to_vec()
            } else {
                b"false ".to_vec()
            }
        }
        ("layer.state", []) => {
            let (active, _) = layers(&mut client);
            numbers((0..32).map(|i| ((active >> i) & 1) as u16))
        }
        ("layer.state", values) => {
            let mask = values
                .iter()
                .enumerate()
                .fold(0u32, |acc, (i, &v)| acc | (u32::from(v != 0) << i));
            ok(client.call(&Request::SetLayers { mask }, done))
        }
        ("keymap.onlyCustom", []) => numbers([u16::from(layout(&mut client).0)]),
        ("keymap.onlyCustom", [n]) => {
            let (_, default_layer) = layout(&mut client);
            ok(client.call(
                &Request::WriteLayout {
                    only_custom: *n == 1,
                    default_layer,
                },
                done,
            ))
        }
        ("settings.defaultLayer", []) => numbers([u16::from(layout(&mut client).1)]),
        ("settings.defaultLayer", [layer]) => {
            let (only_custom, _) = layout(&mut client);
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
        _ => panic!("no HID equivalent for `{line}`"),
    }
}
