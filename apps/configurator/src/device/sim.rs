//! A simulated keyboard backed by the firmware's own settings model. It answers the
//! configuration protocol without hardware, for the demo mode and for tests.

use config_protocol::{
    self as protocol, Description, Event, LoaderState, MAX_CHUNK, MAX_MESSAGE, Reason, Request,
    Response, SaveState, Side, Table,
};
use keyboard_settings::table_sizes as tables;
use keyboard_settings::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, Model};

pub struct Sim {
    board: &'static keyboards::Keyboard,
    model: Model,
    schema: keyboard_settings::Schema,
    keys: Vec<u16>,
    colors: Vec<u8>,
    top: u8,
    save: SaveState,
    pub events: Vec<Event>,
    watching: bool,
    held: [u8; protocol::KEY_BYTES],
    base: u8,
    held_layers: Vec<(usize, u8)>,
    held_overlays: Vec<usize>,
    /// Requests answered, for tests.
    pub served: usize,
    pub saves: usize,
    /// Loader entry: armed by a request, then confirmed as if the key were pressed.
    loader: LoaderState,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new(keyboards::demo())
    }
}

impl Sim {
    /// A keyboard of this model with its factory layers.
    pub fn new(board: &'static keyboards::Keyboard) -> Self {
        let mut model = Model::for_board(board);
        model.screens = board.screen_mode().map(keyboard_screens::Screens::factory);
        let keys = (0..model.key_count())
            .map(|i| model.key(i).unwrap())
            .collect();
        let colors = model.colors().unpack().collect();
        Self {
            board,
            schema: model.schema(),
            model,
            keys,
            colors,
            top: 0,
            save: SaveState::Ready,
            events: Vec::new(),
            watching: false,
            held: [0; protocol::KEY_BYTES],
            base: 0,
            held_layers: Vec::new(),
            held_overlays: Vec::new(),
            served: 0,
            saves: 0,
            loader: LoaderState::KeyRequired,
        }
    }
}

impl Sim {
    /// Presses a key that is up, or releases one that is down. Layer keys change the layer
    /// immediately, treating a simulated press as a hold for dual function keys.
    pub fn toggle_key(&mut self, index: usize) {
        use crate::model::keycode::{Action, TRANSPARENT, decode};
        use hid_reports::names::OVERLAY;
        let Some((byte, mask)) = protocol::key_bit(self.board.rows, self.board.columns, index)
        else {
            return;
        };
        self.held[byte] ^= mask;
        let down = self.held[byte] & mask != 0;
        let key = |layer: u8| {
            self.keys
                .get(usize::from(layer) * self.board.positions() + index)
                .copied()
        };
        let code = key(self.top)
            .filter(|&code| code != TRANSPARENT)
            .or_else(|| key(0));
        let action = decode(code.unwrap_or_default());
        let overlay_held = !self.held_overlays.is_empty();
        if !down {
            self.held_layers.retain(|&(key, _)| key != index);
            self.held_overlays.retain(|&key| key != index);
        } else {
            match action {
                Action::Special(key) if key.code == OVERLAY => self.held_overlays.push(index),
                Action::MultiAction(n) => {
                    let entries = crate::model::multi_actions::parse(self.model.multi_actions());
                    if entries
                        .get(usize::from(n))
                        .is_some_and(|actions| actions[1] == OVERLAY)
                    {
                        self.held_overlays.push(index);
                    }
                }
                Action::LayerLock(layer) if usize::from(layer) < LAYER_NAMES_COUNT => {
                    self.held_layers.clear();
                    self.base = layer;
                }
                Action::LayerToggle(layer)
                    if self.held_layers.is_empty() && usize::from(layer) < LAYER_NAMES_COUNT =>
                {
                    self.base = if self.top == layer { 0 } else { layer };
                }
                Action::LayerShift(layer) | Action::TapHoldLayer { layer, .. }
                    if usize::from(layer) < LAYER_NAMES_COUNT =>
                {
                    self.held_layers.push((index, layer));
                }
                _ => {}
            }
        }
        let top = self
            .board
            .layers
            .iter()
            .take(LAYER_NAMES_COUNT)
            .rposition(|layer| {
                layer.while_held.is_some_and(|pair| {
                    pair.iter()
                        .all(|n| self.held_layers.iter().any(|(_, held)| held == n))
                })
            })
            .map_or_else(
                || {
                    self.held_layers
                        .last()
                        .map_or(self.base, |&(_, layer)| layer)
                },
                |i| i as u8,
            );
        if top != self.top {
            self.top = top;
            self.events.push(Event::Layer(top));
        }
        if self.watching {
            let held = !self.held_overlays.is_empty();
            if overlay_held != held {
                self.events.push(Event::Overlay {
                    toggle: false,
                    held,
                });
            }
            self.events.push(Event::Keys(self.held));
        }
    }

    fn table(&self, table: Table) -> Vec<u8> {
        let words = |w: &mut dyn Iterator<Item = u16>| w.flat_map(u16::to_le_bytes).collect();
        match table {
            Table::Keys => words(&mut self.keys.iter().copied()),
            Table::MultiActions => words(&mut self.model.multi_actions().iter().copied()),
            Table::Chords => words(&mut self.model.chords().iter().copied()),
            Table::Macros => self.model.macros().to_vec(),
            Table::Palette => self.model.palette().to_vec(),
            Table::Colors => self.colors.clone(),
        }
    }

    fn write(&mut self, table: Table, offset: usize, data: &[u8]) -> bool {
        let words = crate::model::words(data);
        let result = match table {
            Table::Keys => {
                let start = offset / 2;
                self.keys[start..start + words.len()].copy_from_slice(&words);
                return true;
            }
            Table::MultiActions => self.model.set_multi_actions(offset / 2, &words),
            Table::Chords => self.model.set_chord_words(offset / 2, &words),
            Table::Macros => self.model.set_macros(offset, data),
            Table::Palette => self.model.set_palette(offset, data),
            Table::Colors => {
                self.colors[offset..offset + data.len()].copy_from_slice(data);
                return true;
            }
        };
        while self.model.remap_step() {}
        result.is_ok()
    }

    fn bounds(&self, table: Table, offset: u16, len: usize) -> bool {
        let offset = usize::from(offset);
        len <= MAX_CHUNK
            && offset.is_multiple_of(table.unit())
            && len.is_multiple_of(table.unit())
            && offset + len <= tables(self.board)[table as usize]
    }

    fn respond(&mut self, request: Request<'_>, scratch: &mut Vec<u8>) -> Vec<u8> {
        let done = |ok: bool, reason| {
            if ok {
                Response::Done
            } else {
                Response::Rejected(reason)
            }
        };
        let layer_ok = |layer: u8| usize::from(layer) < LAYER_NAMES_COUNT;
        let response = match request {
            Request::Describe => Response::Description(Description {
                protocol: protocol::VERSION,
                vendor: self.board.vendor,
                model: self.board.model,
                board: "simulated",
                version: keyboards::VERSION,
                rows: self.board.rows,
                columns: self.board.columns,
                layers: LAYER_NAMES_COUNT as u8,
                scalars: self.schema.fields().len() as u16,
                tables: tables(self.board).map(|n| n as u16),
                layer_name_bytes: LAYER_NAME_BYTES as u8,
                chip_id: None,
                chip_info: None,
            }),
            Request::Snapshot | Request::ReadRecord => {
                let model = &mut self.model;
                model.set_keys(0, &self.keys).unwrap();
                model.set_colors(0, &self.colors).unwrap();
                while model.remap_step() {}
                *scratch = config_client::model::record(model).unwrap();
                let len = scratch.len() as u16;
                if request == Request::Snapshot {
                    let checksum = settings_store::crc32(scratch);
                    *scratch = self.schema.fields().iter().map(|f| *f as u8).collect();
                    Response::Snapshot {
                        checksum,
                        len,
                        fields: scratch,
                        top: self.top,
                        save: self.save,
                    }
                } else {
                    Response::Record {
                        offset: 0,
                        total: len,
                        data: scratch,
                    }
                }
            }
            Request::ReadTable { table, offset, len } => {
                if !self.bounds(table, offset, len.into()) {
                    Response::Rejected(Reason::OutOfRange)
                } else {
                    let at = usize::from(offset);
                    *scratch = self.table(table)[at..at + usize::from(len)].to_vec();
                    Response::Table(scratch)
                }
            }
            Request::WriteTable {
                table,
                offset,
                data,
            } => {
                let ok = self.bounds(table, offset, data.len())
                    && self.write(table, offset.into(), data);
                done(ok, Reason::OutOfRange)
            }
            Request::ScalarInfo { index } => match self.schema.info(index.into()) {
                Some((name, min, max)) => Response::ScalarInfo { name, min, max },
                None => Response::Rejected(Reason::OutOfRange),
            },
            Request::ReadScalar { index } => match self.schema.field(index.into()) {
                Some(field) => Response::Scalar(field.get(self.model.settings())),
                None => Response::Rejected(Reason::OutOfRange),
            },
            Request::WriteScalar { index, value } => done(
                self.schema
                    .field(index.into())
                    .is_some_and(|field| self.model.set(field, value).is_ok()),
                Reason::OutOfRange,
            ),
            Request::ReadScreenStatus if self.model.screens.is_some() => {
                Response::ScreenStatus(protocol::ScreenStatus {
                    bluetooth: Some((0, Some(-59))),
                    signal: Some(78),
                    synchronised: true,
                    locks: 0,
                })
            }
            Request::ReadScreenStatus => Response::Rejected(Reason::Unsupported),
            Request::WriteScreen { right, data } => done(
                self.model.set_screen(right, data).is_ok(),
                Reason::OutOfRange,
            ),
            Request::ReadLayerName { layer } => match self.model.layer_name(layer.into()) {
                Some(name) => {
                    *scratch = name.as_bytes().to_vec();
                    Response::LayerName(core::str::from_utf8(scratch).unwrap_or(""))
                }
                None => Response::Rejected(Reason::OutOfRange),
            },
            Request::WriteLayerName { layer, name } => done(
                self.model.set_layer_name(layer.into(), name).is_ok(),
                Reason::OutOfRange,
            ),
            Request::ReadMode => Response::Mode(self.model.mode()),
            Request::WriteMode { .. } if !self.board.features.lighting => {
                Response::Rejected(Reason::Unsupported)
            }
            Request::WriteMode { mode } => {
                done(self.model.set_mode(mode).is_ok(), Reason::OutOfRange)
            }
            Request::StepMode { next } => {
                let mode = if self.board.features.lighting {
                    keyboard_lighting::step(self.model.mode(), next, self.board.features.animations)
                } else {
                    0
                };
                let _ = self.model.set_mode(mode);
                Response::Mode(mode)
            }
            Request::Layers => Response::Layers {
                active: 1 << self.top,
                top: self.top,
            },
            Request::MoveToLayer { layer } | Request::ActivateLayer { layer } => {
                if layer_ok(layer) {
                    self.held_layers.clear();
                    self.base = layer;
                    self.top = layer;
                    self.events.push(Event::Layer(layer));
                }
                done(layer_ok(layer), Reason::OutOfRange)
            }
            Request::WatchKeys { on } => {
                self.watching = on;
                if on {
                    self.events.push(Event::Keys(self.held));
                }
                Response::Done
            }
            Request::DeactivateLayer { layer } => done(layer_ok(layer), Reason::OutOfRange),
            Request::SetLayers { mask } => done(mask != 0, Reason::OutOfRange),
            Request::Save => {
                self.save = SaveState::Saved;
                self.saves += 1;
                Response::Save(self.save)
            }
            Request::SaveStatus => Response::Save(self.save),
            Request::Loader(step)
            | Request::Maintenance(protocol::Maintenance::UpdateHalves(step)) => {
                use protocol::LoaderStep::{Arm, Confirm, Status};
                self.loader = match (step, self.loader) {
                    (Arm, _) => LoaderState::Waiting,
                    // The simulated key is pressed by the time anyone asks.
                    (Status, LoaderState::Waiting) => LoaderState::Confirmed,
                    (Status, state) => state,
                    (Confirm, LoaderState::Confirmed) => LoaderState::Entering,
                    (Confirm, _) => LoaderState::Unavailable,
                };
                Response::Loader(self.loader)
            }
            Request::ReadDefaultLayer => Response::DefaultLayer(self.model.default_layer() as u8),
            Request::WriteDefaultLayer { layer } => {
                if layer_ok(layer) {
                    self.model.set_default_layer(layer.into());
                }
                done(layer_ok(layer), Reason::OutOfRange)
            }
            Request::ReadKeyscan => Response::Keyscan(self.model.keyscan()),
            Request::WriteKeyscan { interval } => {
                self.model.set_keyscan(interval);
                Response::Done
            }
            Request::TriggerMacro { .. } => Response::Done,
            Request::WatchTelemetry { on: true } if self.board.features.battery => {
                self.events.push(Event::Voltage([3965, 3924]));
                Response::Done
            }
            Request::RefreshBattery { .. }
            | Request::WatchBattery { .. }
            | Request::WatchTelemetry { .. } => {
                done(self.board.features.battery, Reason::Unsupported)
            }
            Request::Telemetry => {
                let side = |device, level| Side {
                    connected: true,
                    device,
                    level: self.board.features.battery.then_some(level),
                    status: self.board.features.battery.then_some(0),
                    version: None,
                };
                Response::Telemetry([side(1, 86), side(2, 72)])
            }
            Request::State(_) | Request::Diagnostics(_) | Request::Maintenance(_) => {
                Response::Rejected(Reason::Unsupported)
            }
        };
        let size = if matches!(response, Response::Record { .. }) {
            protocol::RECORD_LIMIT + 16
        } else {
            MAX_MESSAGE
        };
        let mut buffer = vec![0u8; size];
        protocol::encode(&response, &mut buffer)
            .map(|b| b.to_vec())
            .unwrap_or_default()
    }

    /// Answers one encoded request with an encoded response.
    pub fn exchange(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        self.served += 1;
        let mut scratch = Vec::new();
        let reply = match protocol::decode::<Request<'_>>(message) {
            Some(request) => self.respond(request, &mut scratch),
            None => {
                let mut buffer = [0u8; 8];
                protocol::encode(&Response::Rejected(Reason::Malformed), &mut buffer)
                    .map(|b| b.to_vec())
                    .unwrap_or_default()
            }
        };
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use config_client::{
        Client, Transport,
        model::{read_model, record, write_model},
    };
    use protocol::{Assembler, REPORT};
    use std::{collections::VecDeque, io, time::Duration};

    struct Hid {
        sim: Sim,
        request: Assembler<MAX_MESSAGE>,
        replies: VecDeque<[u8; REPORT]>,
    }

    impl Transport for Hid {
        fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
            if let Some(message) = self.request.push(frame).unwrap() {
                let reply = self.sim.exchange(message.bytes).unwrap();
                self.replies
                    .extend(protocol::frames(message.id, false, &reply));
            }
            Ok(())
        }

        fn read(&mut self, _: Duration) -> io::Result<Option<[u8; REPORT]>> {
            Ok(self.replies.pop_front())
        }
    }

    #[test]
    fn hid_settings_round_trip_for_every_keyboard() {
        for board in keyboards::ALL {
            let mut client = Client::new(Hid {
                sim: Sim::new(board),
                request: Assembler::default(),
                replies: VecDeque::new(),
            });
            let mut device = client.describe().unwrap();
            assert_eq!(device.matching_board(), Some(board));
            device.tables[Table::Keys as usize] += 2;
            assert!(device.matching_board().is_none());
            if let Some(other) = keyboards::ALL.iter().find(|&other| other != board) {
                assert!(matches!(
                    write_model(&mut client, &Model::for_board(other)),
                    Err(config_client::Error::Unexpected)
                ));
            }
            let mut model = read_model(&mut client).unwrap();
            assert_eq!(model.key_count(), board.positions() * LAYER_NAMES_COUNT);
            assert_eq!(model.key(model.key_count()), None);
            model.set_keys(model.key_count() - 1, &[42]).unwrap();
            model.set_layer_name(0, "Edited").unwrap();
            if let Some(last) = tables(board)[Table::Colors as usize].checked_sub(1) {
                model.set_colors(last, &[15]).unwrap();
            } else {
                assert!(model.set_colors(0, &[1]).is_err());
            }
            let bytes = record(&model).unwrap();
            let restored = Model::decode_record_for(board, &bytes).unwrap();
            write_model(&mut client, &restored).unwrap();
            let actual = read_model(&mut client).unwrap();
            assert_eq!(record(&actual).unwrap(), bytes, "{}", board.model);
        }
    }

    fn ask(sim: &mut Sim, request: Request<'_>) -> Vec<u8> {
        let mut buffer = [0u8; MAX_MESSAGE];
        let message = protocol::encode(&request, &mut buffer).unwrap().to_vec();
        sim.exchange(&message).unwrap()
    }

    #[test]
    fn serves_tables_scalars_and_rejections() {
        let mut sim = Sim::default();
        let reply = ask(
            &mut sim,
            Request::ReadTable {
                table: Table::Keys,
                offset: 0,
                len: 4,
            },
        );
        assert_eq!(
            protocol::decode::<Response<'_>>(&reply),
            Some(Response::Table(&[0x29, 0, 0x1e, 0]))
        );
        let reply = ask(
            &mut sim,
            Request::WriteTable {
                table: Table::Keys,
                offset: 1,
                data: &[4, 0],
            },
        );
        assert_eq!(
            protocol::decode::<Response<'_>>(&reply),
            Some(Response::Rejected(Reason::OutOfRange))
        );
        let reply = ask(&mut sim, Request::WriteScalar { index: 0, value: 4 });
        assert_eq!(
            protocol::decode::<Response<'_>>(&reply),
            Some(Response::Rejected(Reason::OutOfRange))
        );
        let reply = ask(&mut sim, Request::MoveToLayer { layer: 1 });
        assert_eq!(
            protocol::decode::<Response<'_>>(&reply),
            Some(Response::Done)
        );
        assert_eq!(sim.events, vec![Event::Layer(1)]);
        assert_eq!(
            protocol::decode::<Response<'_>>(&sim.exchange(&[0xff, 0xff]).unwrap()),
            Some(Response::Rejected(Reason::Malformed))
        );
    }
}
