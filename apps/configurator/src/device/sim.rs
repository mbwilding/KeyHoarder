//! A simulated keyboard backed by the firmware's own settings model. It answers the
//! configuration protocol without hardware, for the demo mode and for tests.

use config_protocol::{
    self as protocol, Description, Event, LoaderState, MAX_CHUNK, MAX_MESSAGE, Reason, Request,
    Response, SaveState, Side, Table,
};
use keyboard_settings::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, Model};

/// Table sizes in bytes as firmware built for this board has them.
fn tables(board: &keyboards::Keyboard) -> [usize; 6] {
    [
        LAYER_NAMES_COUNT * board.positions() * 2,
        774 * 2,
        289 * 2,
        2048,
        64,
        LAYER_NAMES_COUNT * usize::from(board.leds),
    ]
}

pub struct Sim {
    board: &'static keyboards::Keyboard,
    model: Model,
    top: u8,
    save: SaveState,
    pub events: Vec<Event>,
    watching: bool,
    held: [u8; protocol::KEY_BYTES],
    /// The layer to return to when a held layer key is released.
    below: Option<(usize, u8)>,
    /// Requests answered, for tests.
    pub served: usize,
    pub saves: usize,
    /// Loader entry: armed by a request, then confirmed as if the key were pressed.
    loader: LoaderState,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new(&keyboards::DYGMA_DEFY)
    }
}

impl Sim {
    /// A keyboard of this model with its factory layers.
    pub fn new(board: &'static keyboards::Keyboard) -> Self {
        let mut model = Model::default();
        if board == &keyboards::DYGMA_DEFY {
            for (layer, name) in ["Base", "Numpad"].into_iter().enumerate() {
                let _ = model.set_layer_name(layer, name);
            }
        } else {
            let positions = board.positions();
            let leds = usize::from(board.leds);
            let _ = model.set_keys(0, &[0; 800]);
            let _ = model.set_colors(0, &[0; 1780]);
            let palette: Vec<u8> = board.palette.iter().flatten().copied().collect();
            let _ = model.set_palette(0, &palette[..palette.len().min(64)]);
            for (at, layer) in board.layers.iter().enumerate() {
                let _ = model.set_keys(at * positions, layer.keys);
                let _ = model.set_colors(at * leds, layer.colors);
                let _ = model.set_layer_name(at, layer.name);
            }
        }
        Self {
            board,
            model,
            top: 0,
            save: SaveState::Ready,
            events: Vec::new(),
            watching: false,
            held: [0; protocol::KEY_BYTES],
            below: None,
            served: 0,
            saves: 0,
            loader: LoaderState::KeyRequired,
        }
    }
}

fn unit(table: Table) -> usize {
    match table {
        Table::Palette => 4,
        Table::Macros => 1,
        _ => 2,
    }
}

impl Sim {
    /// Presses a key that is up, or releases one that is down. Layer keys change the layer
    /// immediately, treating a simulated press as a hold for dual function keys.
    pub fn toggle_key(&mut self, index: usize) {
        use crate::model::keycode::{Action, TRANSPARENT, decode};
        let Some((byte, mask)) = protocol::key_bit(self.board.rows, self.board.columns, index)
        else {
            return;
        };
        self.held[byte] ^= mask;
        let down = self.held[byte] & mask != 0;
        let key = |layer: u8| {
            self.model
                .key(usize::from(layer) * self.board.positions() + index)
        };
        let code = key(self.top)
            .filter(|&code| code != TRANSPARENT)
            .or_else(|| key(0));
        let action = decode(code.unwrap_or_default());
        let top = match (down, self.below, action) {
            (true, _, Action::LayerLock(layer)) => Some(layer),
            (true, None, Action::LayerToggle(layer)) => {
                Some(if self.top == layer { 0 } else { layer })
            }
            (true, None, Action::LayerShift(layer) | Action::TapHoldLayer { layer, .. })
                if usize::from(layer) < LAYER_NAMES_COUNT =>
            {
                self.below = Some((index, self.top));
                Some(layer)
            }
            (false, Some((key, below)), _) if key == index => {
                self.below = None;
                Some(below)
            }
            _ => None,
        };
        if let Some(top) =
            top.filter(|&top| top != self.top && usize::from(top) < LAYER_NAMES_COUNT)
        {
            self.top = top;
            self.events.push(Event::Layer(top));
        }
        if self.watching {
            self.events.push(Event::Keys(self.held));
        }
    }

    fn table(&self, table: Table) -> Vec<u8> {
        let words = |w: &mut dyn Iterator<Item = u16>| w.flat_map(u16::to_le_bytes).collect();
        match table {
            Table::Keys => words(&mut (0..800).map(|i| self.model.key(i).unwrap_or(0))),
            Table::MultiActions => words(&mut self.model.multi_actions().iter().copied()),
            Table::Chords => words(&mut self.model.chords().iter().copied()),
            Table::Macros => self.model.macros().to_vec(),
            Table::Palette => self.model.palette().to_vec(),
            Table::Colors => self.model.colors().to_vec(),
        }
    }

    fn write(&mut self, table: Table, offset: usize, data: &[u8]) -> bool {
        let words = crate::model::words(data);
        let result = match table {
            Table::Keys => self.model.set_keys(offset / 2, &words),
            Table::MultiActions => self.model.set_multi_actions(offset / 2, &words),
            Table::Chords => self.model.set_chord_words(offset / 2, &words),
            Table::Macros => self.model.set_macros(offset, data),
            Table::Palette => self.model.set_palette(offset, data),
            Table::Colors => self.model.set_colors(offset, data),
        };
        while self.model.remap_step() {}
        result.is_ok()
    }

    fn bounds(&self, table: Table, offset: u16, len: usize) -> bool {
        let offset = usize::from(offset);
        len <= MAX_CHUNK
            && offset.is_multiple_of(unit(table))
            && len.is_multiple_of(unit(table))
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
                version: env!("CARGO_PKG_VERSION"),
                rows: self.board.rows,
                columns: self.board.columns,
                layers: LAYER_NAMES_COUNT as u8,
                scalars: Model::scalar_count() as u16,
                tables: tables(self.board).map(|n| n as u16),
                layer_name_bytes: LAYER_NAME_BYTES as u8,
                chip_id: None,
                chip_info: None,
            }),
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
            Request::ScalarInfo { index } => match Model::scalar_info(index.into()) {
                Some((name, min, max)) => Response::ScalarInfo { name, min, max },
                None => Response::Rejected(Reason::OutOfRange),
            },
            Request::ReadScalar { index } => match self.model.scalar(index.into()) {
                Some(value) => Response::Scalar(value),
                None => Response::Rejected(Reason::OutOfRange),
            },
            Request::WriteScalar { index, value } => done(
                self.model.set_scalar(index.into(), value).is_ok(),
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
            Request::WriteMode { mode } => {
                done(self.model.set_mode(mode).is_ok(), Reason::OutOfRange)
            }
            Request::StepMode { next } => {
                let mode = (self.model.mode() + if next { 1 } else { 10 }) % 11;
                let _ = self.model.set_mode(mode);
                Response::Mode(mode)
            }
            Request::Layers => Response::Layers {
                active: 1 << self.top,
                top: self.top,
            },
            Request::MoveToLayer { layer } | Request::ActivateLayer { layer } => {
                if layer_ok(layer) {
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
            Request::Loader(step) => {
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
            Request::RefreshBattery { .. } | Request::WatchBattery { .. } => {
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
        let mut buffer = [0u8; MAX_MESSAGE];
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
