//! The vendor HID configuration interface. Requests are handled in the same loop as the CDC
//! Focus channel, so one task owns the model.

use crate::{Events, Platform};
use config_protocol::{
    self as protocol, Assembler, Description, LoaderState, LoaderStep, MAX_CHUNK, MAX_MESSAGE,
    REPORT, Reason, Request, Response, SaveState, Table,
};
use embassy_futures::yield_now;
use embassy_usb::{
    Builder,
    class::hid::{self, HidReader, HidReaderWriter, HidWriter, ReadError},
    driver::{Driver, EndpointError},
};
use focus_protocol::{Focus, Model};

const TABLES: [usize; 6] = [800 * 2, 774 * 2, 289 * 2, 2048, 64, 1780];

pub struct Config<'d, D: Driver<'d>> {
    reader: HidReader<'d, D, REPORT>,
    writer: HidWriter<'d, D, REPORT>,
    assembler: Assembler<MAX_MESSAGE>,
}

pub fn build<'d, D: Driver<'d>>(
    builder: &mut Builder<'d, D>,
    state: &'d mut hid::State<'d>,
) -> Config<'d, D> {
    let config = hid::Config {
        report_descriptor: protocol::REPORT_DESCRIPTOR,
        request_handler: None,
        poll_ms: 1,
        max_packet_size: REPORT as u16,
        hid_subclass: hid::HidSubclass::No,
        hid_boot_protocol: hid::HidBootProtocol::None,
    };
    let (reader, writer) =
        HidReaderWriter::<_, REPORT, REPORT>::new(builder, state, config).split();
    Config {
        reader,
        writer,
        assembler: Assembler::default(),
    }
}

/// Work that must follow the reply.
pub enum After {
    Nothing,
    #[cfg_attr(not(feature = "first-save"), allow(dead_code))]
    Save,
    Loader,
}

impl<'d, D: Driver<'d>> Config<'d, D> {
    pub async fn read(&mut self, frame: &mut [u8; REPORT]) -> Result<usize, EndpointError> {
        match self.reader.read(frame).await {
            Ok(n) => Ok(n),
            Err(ReadError::Disabled) => Err(EndpointError::Disabled),
            Err(_) => Ok(0),
        }
    }

    /// Adds a frame and copies a complete message into `input`, returning its ID and length.
    pub fn accept(&mut self, frame: &[u8], input: &mut [u8; MAX_MESSAGE]) -> Option<(u16, usize)> {
        let message = self.assembler.push(frame).ok()??;
        let len = message.bytes.len();
        input[..len].copy_from_slice(message.bytes);
        Some((message.id, len))
    }

    pub async fn send(
        &mut self,
        id: u16,
        event: bool,
        message: &[u8],
    ) -> Result<(), EndpointError> {
        for frame in protocol::frames(id, event, message) {
            self.writer.write(&frame).await?;
            yield_now().await;
        }
        Ok(())
    }

    pub async fn respond(&mut self, id: u16, response: &Response<'_>) -> Result<(), EndpointError> {
        let mut out = [0u8; MAX_MESSAGE];
        let len = match protocol::encode(response, &mut out) {
            Some(bytes) => bytes.len(),
            None => protocol::encode(&Response::Rejected(Reason::Malformed), &mut out)
                .map_or(0, |b| b.len()),
        };
        self.send(id, false, &out[..len]).await
    }

    pub async fn event(&mut self, event: &protocol::Event) -> Result<(), EndpointError> {
        let mut out = [0u8; 16];
        match protocol::encode(event, &mut out) {
            Some(bytes) => {
                let len = bytes.len();
                self.send(0, true, &out[..len]).await
            }
            None => Ok(()),
        }
    }
}

pub fn save_state(focus: &Focus) -> SaveState {
    #[cfg(feature = "first-save")]
    {
        use focus_protocol::image::SaveState as Stored;
        match focus.save_state {
            Stored::Disabled => SaveState::Disabled,
            Stored::Ready => SaveState::Ready,
            Stored::Pending => SaveState::Pending,
            Stored::Verified => SaveState::Saved,
            Stored::Loaded => SaveState::Loaded,
            Stored::Occupied | Stored::Mismatch | Stored::Failed => SaveState::Failed,
        }
    }
    #[cfg(not(feature = "first-save"))]
    {
        let _ = focus;
        SaveState::Disabled
    }
}

fn table_len(table: Table) -> usize {
    TABLES[table as usize]
}

fn words(data: &[u8], out: &mut [u16; MAX_CHUNK / 2]) -> usize {
    let pairs = data.as_chunks::<2>().0;
    for (dst, pair) in out.iter_mut().zip(pairs) {
        *dst = u16::from_le_bytes(*pair);
    }
    pairs.len()
}

fn read_table(model: &Model, table: Table, offset: usize, out: &mut [u8]) {
    let put_words = |out: &mut [u8], source: &mut dyn FnMut(usize) -> u16| {
        for (i, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *pair = source(offset / 2 + i).to_le_bytes();
        }
    };
    match table {
        Table::Keys => put_words(out, &mut |i| model.key(i).unwrap_or(0)),
        Table::Superkeys => put_words(out, &mut |i| model.superkeys()[i]),
        Table::Combos => put_words(out, &mut |i| model.combos()[i]),
        Table::Macros => out.copy_from_slice(&model.macros()[offset..offset + out.len()]),
        Table::Palette => out.copy_from_slice(&model.palette()[offset..offset + out.len()]),
        Table::Colors => out.copy_from_slice(&model.colors()[offset..offset + out.len()]),
    }
}

fn write_table(focus: &mut Focus, table: Table, offset: usize, data: &[u8]) -> Result<(), Reason> {
    let layer = focus.layers().0;
    let model = focus.model_mut();
    let mut buffer = [0u16; MAX_CHUNK / 2];
    let n = words(data, &mut buffer);
    let result = match table {
        Table::Keys => model.set_keys(offset / 2, &buffer[..n]),
        Table::Superkeys => model.set_superkeys(offset / 2, &buffer[..n]),
        Table::Combos => model.set_combo_words(offset / 2, &buffer[..n]),
        Table::Macros => model.set_macros(offset, data),
        Table::Palette => model.set_palette(offset, data, layer),
        Table::Colors => model.set_colors(offset, data, layer),
    };
    result.map_err(|_| Reason::OutOfRange)
}

fn word_table(table: Table) -> bool {
    matches!(table, Table::Keys | Table::Superkeys | Table::Combos)
}

fn bounds(table: Table, offset: u16, len: usize) -> Result<usize, Reason> {
    let offset = usize::from(offset);
    // Palette entries are whole four byte colours and colour map edits come in pairs, as the
    // stock firmware applies them.
    let unit = match table {
        Table::Palette => 4,
        Table::Colors => 2,
        t if word_table(t) => 2,
        _ => 1,
    };
    let aligned = offset.is_multiple_of(unit) && len.is_multiple_of(unit);
    if len > MAX_CHUNK || !aligned || offset + len > table_len(table) {
        return Err(Reason::OutOfRange);
    }
    Ok(offset)
}

pub fn handle<'s>(
    request: Request<'_>,
    focus: &mut Focus,
    events: &Events,
    platform: &impl Platform,
    scratch: &'s mut [u8; MAX_CHUNK],
) -> (Response<'s>, After) {
    let reject = |reason| (Response::Rejected(reason), After::Nothing);
    let response = match request {
        Request::Describe => Response::Description(Description {
            protocol: protocol::VERSION,
            firmware: focus_protocol::VERSION,
            keyboard: dygma_device::defy::usb::PRODUCT,
            rows: 5,
            columns: 16,
            layers: focus.layer_limit(),
            scalars: Model::scalar_count() as u16,
            tables: TABLES.map(|n| n as u16),
            layer_name_bytes: focus_protocol::LAYER_NAME_BYTES as u8,
            chip_id: focus.chip_id(),
            chip_info: focus.chip_info,
        }),
        Request::ReadTable { table, offset, len } => {
            let len = usize::from(len);
            let Ok(offset) = bounds(table, offset, len) else {
                return reject(Reason::OutOfRange);
            };
            read_table(focus.model(), table, offset, &mut scratch[..len]);
            Response::Table(&scratch[..len])
        }
        Request::WriteTable {
            table,
            offset,
            data,
        } => {
            let Ok(offset) = bounds(table, offset, data.len()) else {
                return reject(Reason::OutOfRange);
            };
            match write_table(focus, table, offset, data) {
                Ok(()) => Response::Done,
                Err(reason) => return reject(reason),
            }
        }
        Request::ScalarInfo { index } => match Model::scalar_info(usize::from(index)) {
            Some((name, min, max)) => Response::ScalarInfo { name, min, max },
            None => return reject(Reason::OutOfRange),
        },
        Request::ReadScalar { index } => match focus.model().scalar(usize::from(index)) {
            Some(value) => Response::Scalar(value),
            None => return reject(Reason::OutOfRange),
        },
        Request::WriteScalar { index, value } => {
            let layer = focus.layers().0;
            match focus
                .model_mut()
                .set_scalar(usize::from(index), value, layer)
            {
                Ok(()) => {
                    focus.scalar_written(usize::from(index));
                    Response::Done
                }
                Err(_) => return reject(Reason::OutOfRange),
            }
        }
        Request::ReadLayerName { layer } => {
            let Some(name) = focus.model().layer_name(usize::from(layer)) else {
                return reject(Reason::OutOfRange);
            };
            let len = name.len();
            scratch[..len].copy_from_slice(name.as_bytes());
            match core::str::from_utf8(&scratch[..len]) {
                Ok(name) => Response::LayerName(name),
                Err(_) => return reject(Reason::Malformed),
            }
        }
        Request::WriteLayerName { layer, name } => {
            match focus.model_mut().set_layer_name(usize::from(layer), name) {
                Ok(()) => Response::Done,
                Err(_) => return reject(Reason::OutOfRange),
            }
        }
        Request::ReadMode => Response::Mode(focus.model().mode()),
        Request::WriteMode { mode } => {
            let layer = focus.layers().0;
            match focus.model_mut().set_mode(mode, layer) {
                Ok(()) => Response::Done,
                Err(_) => return reject(Reason::OutOfRange),
            }
        }
        Request::Layers => {
            let (top, active) = focus.layers();
            Response::Layers { active, top }
        }
        Request::MoveToLayer { layer } => {
            if !focus.move_to_layer(layer) {
                return reject(Reason::OutOfRange);
            }
            Response::Done
        }
        Request::SaveStatus => Response::Save(save_state(focus)),
        Request::ReadLayout => {
            let (only_custom, default_layer) = focus.layout();
            Response::Layout {
                only_custom,
                default_layer,
            }
        }
        Request::WriteLayout {
            only_custom,
            default_layer,
        } => {
            let (was_custom, was_default) = focus.layout();
            if only_custom != was_custom {
                focus.set_only_custom(only_custom);
            }
            if default_layer != was_default {
                focus.set_default_layer(default_layer);
            }
            Response::Done
        }
        Request::ReadKeyscan => Response::Keyscan(focus.keyscan()),
        Request::WriteKeyscan { interval } => {
            focus.set_keyscan(interval);
            Response::Done
        }
        Request::ActivateLayer { layer } if focus.activate_layer(layer) => Response::Done,
        Request::DeactivateLayer { layer } if focus.deactivate_layer(layer) => Response::Done,
        Request::SetLayers { mask } if focus.set_layer_mask(mask) => Response::Done,
        Request::ActivateLayer { .. }
        | Request::DeactivateLayer { .. }
        | Request::SetLayers { .. } => {
            return reject(Reason::OutOfRange);
        }
        Request::StepMode { next } => {
            focus.step_mode(next);
            Response::Mode(focus.model().mode())
        }
        Request::TriggerMacro { id } if focus.trigger_macro(id) => Response::Done,
        Request::TriggerMacro { .. } => return reject(Reason::OutOfRange),
        Request::Telemetry => {
            let telemetry = focus.telemetry();
            let side = |info: &dygma_split_link::wired::Info, cable| protocol::Side {
                connected: info.connected,
                device: info.device(cable),
                level: info.level,
                status: info.status,
                version: info.version,
            };
            Response::Telemetry([side(&telemetry.left, 1), side(&telemetry.right, 2)])
        }
        Request::RefreshBattery { right } => {
            focus.battery_status_read(if right {
                dygma_protocol::Side::Right
            } else {
                dygma_protocol::Side::Left
            });
            Response::Done
        }
        Request::State(kind) => {
            let words = focus.engine_state(kind as u8);
            for (pair, word) in scratch.as_chunks_mut::<2>().0.iter_mut().zip(words) {
                *pair = word.to_le_bytes();
            }
            Response::Table(&scratch[..2 * words.len()])
        }
        Request::Diagnostics(kind) => return diagnostics(kind, focus, scratch),
        Request::Save => return save(focus),
        Request::Loader(step) => return loader(step, focus, events, platform),
    };
    (response, After::Nothing)
}

fn diagnostics<'s>(
    kind: protocol::Diagnostic,
    focus: &mut Focus,
    scratch: &'s mut [u8; MAX_CHUNK],
) -> (Response<'s>, After) {
    let response = match kind {
        #[cfg(feature = "settings-diagnostics")]
        protocol::Diagnostic::SettingsPages => {
            use dygma_device::diagnostic_wire::SettingsPages;
            Response::Pages(match focus.settings_pages {
                SettingsPages::Unknown => protocol::Pages::Unknown,
                SettingsPages::ReadFailed => protocol::Pages::ReadFailed,
                SettingsPages::Scanned { loader, blank } => {
                    protocol::Pages::Scanned { loader, blank }
                }
            })
        }
        #[cfg(feature = "spi-diagnostics")]
        protocol::Diagnostic::Spi => {
            let len = focus.spi_words(scratch);
            Response::Table(&scratch[..len])
        }
        #[allow(unreachable_patterns)]
        _ => {
            let _ = (focus, scratch);
            Response::Rejected(Reason::Unsupported)
        }
    };
    (response, After::Nothing)
}

fn save<'s>(focus: &mut Focus) -> (Response<'s>, After) {
    #[cfg(feature = "first-save")]
    {
        use focus_protocol::image::SaveState as Stored;
        if !matches!(focus.save_state, Stored::Disabled | Stored::Pending) {
            focus.save_state = Stored::Pending;
            return (Response::Save(SaveState::Pending), After::Save);
        }
    }
    (Response::Save(save_state(focus)), After::Nothing)
}

fn loader<'s>(
    step: LoaderStep,
    focus: &mut Focus,
    events: &Events,
    platform: &impl Platform,
) -> (Response<'s>, After) {
    if !focus.loader_available() {
        #[cfg(feature = "key-confirm")]
        events.boot_key.cancel();
        return (Response::Loader(LoaderState::Unavailable), After::Nothing);
    }
    #[cfg(feature = "key-confirm")]
    {
        use focus_protocol::boot_key::KeyStatus;
        let now = platform.now_ms();
        let key = &events.boot_key;
        let state = |status| match status {
            KeyStatus::KeyRequired => LoaderState::KeyRequired,
            KeyStatus::Waiting => LoaderState::Waiting,
            KeyStatus::Confirmed => LoaderState::Confirmed,
        };
        match step {
            LoaderStep::Status => (Response::Loader(state(key.status(now))), After::Nothing),
            LoaderStep::Arm if key.arm(now) => {
                (Response::Loader(LoaderState::Waiting), After::Nothing)
            }
            LoaderStep::Confirm if key.confirm(now) && focus.request_loader() => {
                (Response::Loader(LoaderState::Entering), After::Loader)
            }
            _ => (Response::Loader(LoaderState::Unavailable), After::Nothing),
        }
    }
    #[cfg(not(feature = "key-confirm"))]
    {
        let _ = (events, platform);
        match step {
            LoaderStep::Confirm if focus.request_loader() => {
                (Response::Loader(LoaderState::Entering), After::Loader)
            }
            LoaderStep::Status | LoaderStep::Arm => {
                (Response::Loader(LoaderState::Confirmed), After::Nothing)
            }
            LoaderStep::Confirm => (Response::Loader(LoaderState::Unavailable), After::Nothing),
        }
    }
}
