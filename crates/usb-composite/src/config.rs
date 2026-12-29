//! HID configuration interface. One task owns the configuration and handles each
//! request before reading the next.

use crate::{Events, Platform};
use config_protocol::{
    self as protocol, Assembler, Description, LoaderState, LoaderStep, MAX_CHUNK, MAX_MESSAGE,
    REPORT, Reason, Request, Response, SaveState, Table,
};
use embassy_futures::{
    select::{Either, select},
    yield_now,
};
use embassy_usb::{
    Builder,
    class::hid::{self, HidReader, HidReaderWriter, HidWriter, ReadError},
    driver::{Driver, EndpointError},
};
use keyboard_engine::geometry::{COLORS, KEYS, LIGHTING, PALETTE_BYTES};
use keyboard_links::Recovery;
#[cfg(feature = "maintenance")]
use keyboard_links::Side;
use keyboard_settings::{Configuration, Model};

const TABLES: [usize; 6] = [KEYS * 2, 774 * 2, 289 * 2, 2048, PALETTE_BYTES, COLORS];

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
    Save,
    Loader,
    #[cfg(feature = "maintenance")]
    Maintenance(protocol::Maintenance),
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
        let mut out = [0u8; 24];
        match protocol::encode(event, &mut out) {
            Some(bytes) => {
                let len = bytes.len();
                self.send(0, true, &out[..len]).await
            }
            None => Ok(()),
        }
    }
}

pub fn save_state(config: &Configuration) -> SaveState {
    use keyboard_settings::SaveState as Stored;
    match config.save_state {
        Stored::Disabled => SaveState::Disabled,
        Stored::Ready => SaveState::Ready,
        Stored::Pending => SaveState::Pending,
        Stored::Saved => SaveState::Saved,
        Stored::Loaded => SaveState::Loaded,
        Stored::Failed => SaveState::Failed,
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
        Table::MultiActions => put_words(out, &mut |i| model.multi_actions()[i]),
        Table::Chords => put_words(out, &mut |i| model.chords()[i]),
        Table::Macros => out.copy_from_slice(&model.macros()[offset..offset + out.len()]),
        Table::Palette => out.copy_from_slice(&model.palette()[offset..offset + out.len()]),
        Table::Colors => {
            for (i, byte) in (offset..).zip(out) {
                *byte = model.colors().get(i).unwrap();
            }
        }
    }
}

fn write_table(
    config: &mut Configuration,
    table: Table,
    offset: usize,
    data: &[u8],
) -> Result<(), Reason> {
    let model = config.model_mut();
    let mut buffer = [0u16; MAX_CHUNK / 2];
    let n = words(data, &mut buffer);
    let result = match table {
        Table::Keys => model.set_keys(offset / 2, &buffer[..n]),
        Table::MultiActions => model.set_multi_actions(offset / 2, &buffer[..n]),
        Table::Chords => model.set_chord_words(offset / 2, &buffer[..n]),
        Table::Macros => model.set_macros(offset, data),
        Table::Palette => model.set_palette(offset, data),
        Table::Colors => model.set_colors(offset, data),
    };
    result.map_err(|_| Reason::OutOfRange)
}

fn bounds(table: Table, offset: u16, len: usize) -> Result<usize, Reason> {
    let offset = usize::from(offset);
    let unit = table.unit();
    let aligned = offset.is_multiple_of(unit) && len.is_multiple_of(unit);
    if len > MAX_CHUNK || !aligned || offset + len > table_len(table) {
        return Err(Reason::OutOfRange);
    }
    Ok(offset)
}

const _: () = assert!(keyboard_settings::MAX_RECORD <= protocol::RECORD_LIMIT);

pub fn record_part<'a>(
    model: &Model,
    offset: usize,
    scratch: &'a mut [u8; MAX_CHUNK],
) -> Response<'a> {
    let total = model.encode_part(offset, scratch);
    Response::Record {
        offset: offset as u16,
        total: total as u16,
        data: &scratch[..(total - offset).min(MAX_CHUNK)],
    }
}

/// Keep the split link responsive on short cable deadlines. Record work yields between
/// pieces of this size.
const RECORD_PIECE: usize = 64;

pub async fn finish_snapshot(response: &mut Response<'_>, model: &Model) {
    let Response::Snapshot { checksum, len, .. } = response else {
        return;
    };
    let layout = model.record_layout();
    let (mut crc, mut at) = (!0, 0);
    loop {
        yield_now().await;
        let mut piece = [0; RECORD_PIECE];
        let total = model.encode_laid_out(&layout, at, &mut piece);
        let n = (total - at).min(RECORD_PIECE);
        crc = settings_store::crc32_update(crc, &piece[..n]);
        at += n;
        if at == total {
            break;
        }
    }
    (*checksum, *len) = (!crc, at as u16);
}

pub fn handle<'s>(
    request: Request<'_>,
    config: &mut Configuration,
    events: &Events,
    platform: &impl Platform,
    scratch: &'s mut [u8; MAX_CHUNK],
) -> (Response<'s>, After) {
    let reject = |reason| (Response::Rejected(reason), After::Nothing);
    let response = match request {
        Request::Describe => {
            let identity = platform.identity();
            Response::Description(Description {
                protocol: protocol::VERSION,
                vendor: identity.vendor,
                model: identity.model,
                board: identity.board,
                version: identity.version,
                rows: identity.rows,
                columns: identity.columns,
                layers: keyboard_engine::geometry::LAYERS as u8,
                scalars: Model::scalar_count() as u16,
                tables: TABLES.map(|n| n as u16),
                layer_name_bytes: keyboard_settings::LAYER_NAME_BYTES as u8,
                chip_id: config.chip_id(),
                chip_info: config.chip_info,
            })
        }
        Request::Snapshot => {
            let fields = keyboard_settings::SCHEMA.fields();
            for (dst, field) in scratch.iter_mut().zip(fields) {
                *dst = *field as u8;
            }
            Response::Snapshot {
                checksum: 0,
                len: 0,
                fields: &scratch[..fields.len()],
                top: config.layers().0,
                save: save_state(config),
            }
        }
        Request::ReadRecord => record_part(config.model(), 0, scratch),
        Request::ReadTable { table, offset, len } => {
            let len = usize::from(len);
            let Ok(offset) = bounds(table, offset, len) else {
                return reject(Reason::OutOfRange);
            };
            read_table(config.model(), table, offset, &mut scratch[..len]);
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
            match write_table(config, table, offset, data) {
                Ok(()) => Response::Done,
                Err(reason) => return reject(reason),
            }
        }
        Request::ScalarInfo { index } => match Model::scalar_info(usize::from(index)) {
            Some((name, min, max)) => Response::ScalarInfo { name, min, max },
            None => return reject(Reason::OutOfRange),
        },
        Request::ReadScalar { index } => match config.model().scalar(usize::from(index)) {
            Some(value) => Response::Scalar(value),
            None => return reject(Reason::OutOfRange),
        },
        Request::WriteScalar { index, value } => {
            match config.model_mut().set_scalar(usize::from(index), value) {
                Ok(()) => {
                    config.scalar_written(usize::from(index));
                    #[cfg(has_battery)]
                    if keyboard_settings::SCHEMA.field(usize::from(index))
                        == Some(keyboard_settings::Field::BatterySaving)
                    {
                        events.battery_saving.set(Some(config.saving_mode()));
                    }
                    Response::Done
                }
                Err(_) => return reject(Reason::OutOfRange),
            }
        }
        #[cfg(feature = "screens")]
        Request::ReadScreenStatus if config.model().screens.is_some() => {
            let (signal, synchronised) = events.screen_link.get();
            Response::ScreenStatus(protocol::ScreenStatus {
                bluetooth: events.screen_host.get(),
                locks: events.leds(),
                signal,
                synchronised,
            })
        }
        Request::ReadScreenStatus => return reject(Reason::Unsupported),
        #[cfg(feature = "screens")]
        Request::WriteScreen { right, data } if config.model().screens.is_some() => {
            if config.model_mut().set_screen(right, data).is_err() {
                return reject(Reason::OutOfRange);
            }
            Response::Done
        }
        Request::WriteScreen { .. } => return reject(Reason::Unsupported),
        Request::ReadLayerName { layer } => {
            let Some(name) = config.model().layer_name(usize::from(layer)) else {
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
            match config.model_mut().set_layer_name(usize::from(layer), name) {
                Ok(()) => Response::Done,
                Err(_) => return reject(Reason::OutOfRange),
            }
        }
        Request::ReadMode => Response::Mode(if LIGHTING { config.model().mode() } else { 0 }),
        Request::WriteMode { .. } if !LIGHTING => return reject(Reason::Unsupported),
        Request::WriteMode { mode } => match config.model_mut().set_mode(mode) {
            Ok(()) => Response::Done,
            Err(_) => return reject(Reason::OutOfRange),
        },
        Request::Layers => {
            let (top, active) = config.layers();
            Response::Layers { active, top }
        }
        Request::MoveToLayer { layer } => {
            if !config.move_to_layer(layer) {
                return reject(Reason::OutOfRange);
            }
            Response::Done
        }
        Request::SaveStatus => Response::Save(save_state(config)),
        Request::ReadDefaultLayer => Response::DefaultLayer(config.default_layer()),
        Request::WriteDefaultLayer { layer } => {
            if layer != config.default_layer() {
                config.set_default_layer(layer);
            }
            Response::Done
        }
        Request::ReadKeyscan => Response::Keyscan(config.keyscan()),
        Request::WriteKeyscan { interval } => {
            config.set_keyscan(interval);
            Response::Done
        }
        Request::ActivateLayer { layer } if config.activate_layer(layer) => Response::Done,
        Request::DeactivateLayer { layer } if config.deactivate_layer(layer) => Response::Done,
        Request::SetLayers { mask } if config.set_layer_mask(mask) => Response::Done,
        Request::ActivateLayer { .. }
        | Request::DeactivateLayer { .. }
        | Request::SetLayers { .. } => {
            return reject(Reason::OutOfRange);
        }
        Request::StepMode { next } => {
            config.step_mode(next);
            Response::Mode(config.model().mode())
        }
        Request::TriggerMacro { id } if config.trigger_macro(id) => Response::Done,
        Request::TriggerMacro { .. } => return reject(Reason::OutOfRange),
        Request::WatchKeys { on } => {
            events.watch_keys(on);
            Response::Done
        }
        #[cfg(has_battery)]
        Request::WatchBattery { on } => {
            events.watch(on.then_some(crate::Watch::Battery));
            Response::Done
        }
        #[cfg(has_battery)]
        Request::WatchTelemetry { on } => {
            events.watch(on.then_some(crate::Watch::Telemetry));
            Response::Done
        }
        #[cfg(not(has_battery))]
        Request::WatchBattery { .. }
        | Request::WatchTelemetry { .. }
        | Request::RefreshBattery { .. } => {
            return reject(Reason::Unsupported);
        }
        Request::Telemetry => Response::Telemetry(protocol::Side::telemetry(config.telemetry())),
        #[cfg(has_battery)]
        Request::RefreshBattery { right } => {
            config.battery_status_read(if right {
                keyboard_links::Side::Right
            } else {
                keyboard_links::Side::Left
            });
            Response::Done
        }
        Request::State(kind) => {
            let words = config.engine_state(kind as u8);
            for (pair, word) in scratch.as_chunks_mut::<2>().0.iter_mut().zip(words) {
                *pair = word.to_le_bytes();
            }
            Response::Table(&scratch[..2 * words.len()])
        }
        #[cfg(feature = "half-probe")]
        Request::Diagnostics(protocol::Diagnostic::HalfLoaders) => {
            let Some(bytes) = platform
                .half_loaders()
                .filter(|data| data.len() <= MAX_CHUNK)
            else {
                return reject(Reason::Unsupported);
            };
            scratch[..bytes.len()].copy_from_slice(bytes);
            Response::Table(&scratch[..bytes.len()])
        }
        Request::Diagnostics(kind) => return diagnostics(kind, config, scratch),
        Request::Save => return save(config),
        Request::Loader(step) => return loader(step, None, config, events, platform),
        #[cfg(feature = "maintenance")]
        Request::Maintenance(action) if platform.maintenance_available() => {
            use protocol::Maintenance::*;
            if matches!(action, LeftRecovery(_) | RightRecovery(_) | UpdateHalves(_))
                && !platform.scanner_service_available()
            {
                return reject(Reason::Unsupported);
            }
            let (step, target) = match action {
                LeftRecovery(step) => (step, Recovery::Half(Side::Left)),
                RightRecovery(step) => (step, Recovery::Half(Side::Right)),
                UpdateHalves(step) => {
                    if !matches!(save_state(config), SaveState::Loaded | SaveState::Saved) {
                        events.cancel_confirmation();
                        return reject(Reason::Busy);
                    }
                    (step, Recovery::Update)
                }
                RestartController | RestartHalves => {
                    return (Response::Done, After::Maintenance(action));
                }
                _ => return reject(Reason::Unsupported),
            };
            return loader(step, Some(target), config, events, platform);
        }
        Request::Maintenance(_) => return reject(Reason::Unsupported),
    };
    #[cfg(all(feature = "radio-trial", feature = "loader-key"))]
    if matches!(response, Response::Done)
        && matches!(
            request,
            Request::WriteTable { .. }
                | Request::WriteScalar { .. }
                | Request::WriteLayerName { .. }
                | Request::WriteMode { .. }
                | Request::WriteDefaultLayer { .. }
                | Request::WriteKeyscan { .. }
        )
    {
        events.maintenance.edited.set(true);
    }
    (response, After::Nothing)
}

fn diagnostics<'s>(
    kind: protocol::Diagnostic,
    config: &mut Configuration,
    scratch: &'s mut [u8; MAX_CHUNK],
) -> (Response<'s>, After) {
    let response = match kind {
        #[cfg(all(feature = "settings-diagnostics", feature = "registration-replay"))]
        protocol::Diagnostic::SettingsPages => {
            use keyboard_links::SettingsPages;
            Response::Pages(match config.settings_pages {
                SettingsPages::Unknown => protocol::Pages::Unknown,
                SettingsPages::ReadFailed => protocol::Pages::ReadFailed,
                SettingsPages::Scanned { loader, blank } => {
                    protocol::Pages::Scanned { loader, blank }
                }
            })
        }
        #[cfg(feature = "spi-diagnostics")]
        protocol::Diagnostic::Spi => {
            let len = config.spi_words(scratch);
            Response::Table(&scratch[..len])
        }
        #[allow(unreachable_patterns)]
        _ => {
            let _ = (config, scratch);
            Response::Rejected(Reason::Unsupported)
        }
    };
    (response, After::Nothing)
}

fn save<'s>(config: &mut Configuration) -> (Response<'s>, After) {
    use keyboard_settings::SaveState as Stored;
    if !matches!(config.save_state, Stored::Disabled | Stored::Pending) {
        config.save_state = Stored::Pending;
        return (Response::Save(SaveState::Pending), After::Save);
    }
    (Response::Save(save_state(config)), After::Nothing)
}

fn loader<'s>(
    step: LoaderStep,
    _recovery: Option<Recovery>,
    config: &mut Configuration,
    events: &Events,
    platform: &impl Platform,
) -> (Response<'s>, After) {
    if !config.loader_available() {
        #[cfg(feature = "key-confirm")]
        events.cancel_confirmation();
        return (Response::Loader(LoaderState::Unavailable), After::Nothing);
    }
    #[cfg(feature = "key-confirm")]
    {
        use keyboard_settings::boot_key::KeyStatus;
        let now = platform.now_ms();
        #[cfg(not(feature = "maintenance"))]
        let key = &events.boot_key;
        #[cfg(feature = "maintenance")]
        let key = {
            if step != LoaderStep::Arm && events.maintenance.recovery_armed.get() != _recovery {
                return (Response::Loader(LoaderState::KeyRequired), After::Nothing);
            }
            let (left, right) = (&events.boot_key, &events.maintenance.right_key);
            let use_right = match _recovery {
                Some(Recovery::Half(Side::Left)) => true,
                // Either half can confirm, so one that stopped working can still be updated.
                Some(Recovery::Update) if step == LoaderStep::Arm => !left.connected(),
                Some(Recovery::Update) => right.status(now) != KeyStatus::KeyRequired,
                _ => false,
            };
            let (key, other) = if use_right {
                (right, left)
            } else {
                (left, right)
            };
            if step == LoaderStep::Arm {
                other.cancel();
            }
            key
        };
        let state = |status| match status {
            KeyStatus::KeyRequired => LoaderState::KeyRequired,
            KeyStatus::Waiting => LoaderState::Waiting,
            KeyStatus::Confirmed => LoaderState::Confirmed,
        };
        match step {
            LoaderStep::Status => (Response::Loader(state(key.status(now))), After::Nothing),
            LoaderStep::Arm if key.arm(now) => {
                #[cfg(feature = "maintenance")]
                events.maintenance.recovery_armed.set(_recovery);
                (Response::Loader(LoaderState::Waiting), After::Nothing)
            }
            LoaderStep::Confirm if key.confirm(now) => {
                #[cfg(feature = "maintenance")]
                if let Some(target) = _recovery {
                    let action = match target {
                        Recovery::Update => protocol::Maintenance::UpdateHalves(step),
                        Recovery::Half(Side::Left) => protocol::Maintenance::LeftRecovery(step),
                        Recovery::Half(Side::Right) => protocol::Maintenance::RightRecovery(step),
                    };
                    return (
                        Response::Loader(LoaderState::Entering),
                        After::Maintenance(action),
                    );
                }
                if config.request_loader() {
                    (Response::Loader(LoaderState::Entering), After::Loader)
                } else {
                    (Response::Loader(LoaderState::Unavailable), After::Nothing)
                }
            }
            _ => (Response::Loader(LoaderState::Unavailable), After::Nothing),
        }
    }
    #[cfg(not(feature = "key-confirm"))]
    {
        let _ = (events, platform);
        match step {
            LoaderStep::Confirm if config.request_loader() => {
                (Response::Loader(LoaderState::Entering), After::Loader)
            }
            LoaderStep::Status | LoaderStep::Arm => {
                (Response::Loader(LoaderState::Confirmed), After::Nothing)
            }
            LoaderStep::Confirm => (Response::Loader(LoaderState::Unavailable), After::Nothing),
        }
    }
}

pub(crate) fn refresh(config: &mut Configuration, events: &Events) {
    config.set_telemetry(events.telemetry.get());
    if LIGHTING {
        config.sync_display(&events.change_display());
    }
    config.update_keyboard(&events.keyboard.borrow());
}

pub(crate) async fn apply_edits(config: &mut Configuration, events: &Events) {
    #[cfg(feature = "rf-replay")]
    if let Some(event) = config.take_side_event() {
        events
            .wireless
            .record(&event, &mut events.inputs.borrow_mut());
    }
    if let Some(value) = config.take_keyscan_interval() {
        events.keyscan.set(Some(value));
    }
    while config.remap_step() {
        yield_now().await;
    }
    apply_settings(config, events, false);
}

pub(crate) fn apply_settings(config: &mut Configuration, events: &Events, starting: bool) {
    #[cfg(feature = "screens")]
    if let Some(screens) = config.model().screens
        && events.screens.get() != Some(screens)
    {
        events.screens.set(Some(screens));
        events.screens_changed.set(true);
    }
    #[cfg(feature = "layer-names")]
    events.layer_names.replace(*config.model().layer_names());
    #[cfg(feature = "radio-trial")]
    {
        events
            .maintenance
            .bluetooth_colours
            .set(keyboard_settings::Field::BluetoothColours.get(config.model().settings()) != 0);
        events.maintenance.bluetooth_layers.set(None);
    }
    let mut keyboard = events.keyboard.borrow_mut();
    if starting {
        #[cfg(feature = "rf-replay")]
        events.wireless.load(config);
        #[cfg(has_battery)]
        events.battery_saving.set(Some(config.saving_mode()));
        let previous = keyboard.top_layer();
        config.apply_keyboard(&mut keyboard);
        if keyboard.top_layer() != previous {
            events.notify_layer(keyboard.top_layer());
        }
    } else {
        config.apply_keyboard_with(&mut keyboard, |out| events.output(out));
    }
    #[cfg(feature = "radio-trial")]
    events.refresh_bluetooth(&keyboard);
    if LIGHTING {
        let mut display = events.change_display();
        config.apply_lighting(&mut display);
        display.set_layer(keyboard.top_layer());
    }
}

#[cfg(all(feature = "radio-trial", feature = "loader-key"))]
async fn live_write(
    events: &Events,
    write: impl Future<Output = Result<(), EndpointError>>,
) -> Result<bool, EndpointError> {
    let control = async {
        while !events.loader_requested.get() && !events.maintenance.pair_requested.get() {
            events.config_wake.wait().await;
        }
    };
    match select(control, write).await {
        Either::First(()) => {
            events.config_wake.signal(());
            Ok(false)
        }
        Either::Second(result) => result.map(|()| true),
    }
}

impl<'d, D: Driver<'d>> Config<'d, D> {
    fn reset_subscriptions(events: &Events) {
        events.watch_keys(false);
        #[cfg(has_battery)]
        events.watch(None);
        #[cfg(feature = "key-confirm")]
        events.cancel_confirmation();
    }

    pub async fn run(
        &mut self,
        config: &mut Configuration,
        events: &Events,
        platform: &mut impl Platform,
    ) -> Result<(), EndpointError> {
        config.reset_session();
        self.assembler = Assembler::default();
        Self::reset_subscriptions(events);
        platform.session(config);
        while config.remap_step() {
            yield_now().await;
        }
        apply_settings(config, events, true);
        if let Some(value) = config.take_keyscan_interval() {
            events.keyscan.set(Some(value));
        }
        config.set_bootloader_available(platform.loader_available());
        let mut frame = [0; REPORT];
        loop {
            #[cfg(feature = "loader-key")]
            if events.loader_requested.take() && events.online() {
                #[cfg(feature = "radio-trial")]
                events.maintenance.pair_requested.set(false);
                platform.enter_loader_from_key().await;
                config.set_bootloader_available(platform.loader_available());
            }
            #[cfg(all(feature = "radio-trial", feature = "loader-key"))]
            if events.maintenance.pair_requested.take() {
                use keyboard_settings::boot_key::KeyStatus;
                let now = platform.now_ms();
                let links = events.telemetry.get();
                let action = events.maintenance.bluetooth_action.get();
                let available = action < 5
                    || events
                        .maintenance
                        .bluetooth_slots
                        .get()
                        .get(usize::from(action - 5))
                        .copied()
                        == Some(true);
                if events.online()
                    && platform.maintenance_available()
                    && links.left.wired()
                    && links.right.wired()
                    && !events.maintenance.edited.get()
                    && matches!(
                        save_state(config),
                        SaveState::Ready | SaveState::Loaded | SaveState::Saved
                    )
                    && available
                    && events.boot_key.status(now) == KeyStatus::KeyRequired
                    && events.maintenance.right_key.status(now) == KeyStatus::KeyRequired
                {
                    events.maintenance.bluetooth_requested.set(true);
                    events.maintenance.stop.signal(());
                    core::future::pending::<()>().await;
                }
            }
            match select(self.read(&mut frame), events.config_wake.wait()).await {
                Either::First(n) => {
                    let n = n?;
                    self.request(&frame[..n], config, events, platform).await?;
                }
                Either::Second(()) => {
                    while let Some(event) = events.take_config_event() {
                        #[cfg(all(feature = "radio-trial", feature = "loader-key"))]
                        if !live_write(events, self.event(&event)).await? {
                            break;
                        }
                        #[cfg(not(all(feature = "radio-trial", feature = "loader-key")))]
                        self.event(&event).await?;
                    }
                }
            }
            yield_now().await;
        }
    }

    async fn stream_record(
        &mut self,
        id: u16,
        model: &Model,
        scratch: &mut [u8; MAX_CHUNK],
    ) -> Result<(), EndpointError> {
        let layout = model.record_layout();
        let mut offset = 0;
        loop {
            let mut total = 0;
            for (i, piece) in scratch.chunks_mut(RECORD_PIECE).enumerate() {
                yield_now().await;
                total = model.encode_laid_out(&layout, offset + i * RECORD_PIECE, piece);
            }
            let data = &scratch[..(total - offset).min(MAX_CHUNK)];
            let end = offset + data.len();
            self.respond(
                id,
                &Response::Record {
                    offset: offset as u16,
                    total: total as u16,
                    data,
                },
            )
            .await?;
            if end == total {
                return Ok(());
            }
            offset = end;
        }
    }

    async fn request(
        &mut self,
        frame: &[u8],
        config: &mut Configuration,
        events: &Events,
        platform: &mut impl Platform,
    ) -> Result<(), EndpointError> {
        let mut input = [0u8; MAX_MESSAGE];
        let Some((id, len)) = self.accept(frame, &mut input) else {
            return Ok(());
        };
        refresh(config, events);
        let mut scratch = [0u8; MAX_CHUNK];
        let (mut response, after) = match protocol::decode::<Request<'_>>(&input[..len]) {
            Some(Request::ReadRecord) => {
                return self.stream_record(id, config.model(), &mut scratch).await;
            }
            Some(request) => handle(request, config, events, platform, &mut scratch),
            None => (Response::Rejected(Reason::Malformed), After::Nothing),
        };
        finish_snapshot(&mut response, config.model()).await;
        apply_edits(config, events).await;
        if !matches!(after, After::Save) {
            self.respond(id, &response).await?;
        }
        match after {
            After::Nothing => {}
            #[cfg(feature = "maintenance")]
            After::Maintenance(action) => {
                use protocol::Maintenance::*;
                platform.drain_reply().await;
                if platform.maintenance_available() {
                    events.cancel_confirmation();
                    match action {
                        RestartHalves => events.maintenance.restart_halves.set(true),
                        RestartController | RightRecovery(_) | LeftRecovery(_)
                        | UpdateHalves(_) => {
                            events.maintenance.recover.set(match action {
                                UpdateHalves(_) => Some(Recovery::Update),
                                LeftRecovery(_) => Some(Recovery::Half(Side::Left)),
                                RightRecovery(_) => Some(Recovery::Half(Side::Right)),
                                _ => None,
                            });
                            events.maintenance.stop.signal(());
                            core::future::pending::<()>().await;
                        }
                        _ => (),
                    }
                }
            }
            After::Save => {
                #[cfg(feature = "first-save")]
                {
                    config.save_state = platform.save(config).await;
                    #[cfg(all(feature = "radio-trial", feature = "loader-key"))]
                    if save_state(config) == SaveState::Saved {
                        events.maintenance.edited.set(false);
                    }
                }
                self.respond(id, &Response::Save(save_state(config)))
                    .await?;
            }
            After::Loader => {
                if config.take_bootloader_request() {
                    platform.enter_loader().await;
                    config.set_bootloader_available(false);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn only_a_half_on_its_battery_reads_low() {
    let events = Events::new();
    let mut t = keyboard_links::Telemetry::new();
    t.right.connected = true;
    for (level, status, low) in [
        (Some(20), Some(0), true),
        (Some(21), Some(0), false),
        (Some(5), Some(1), false),
        (Some(5), None, false),
        (None, Some(0), false),
    ] {
        (t.right.level, t.right.status) = (level, status);
        events.set_telemetry(t);
        assert_eq!(events.battery_low(), low);
    }
    (t.right.level, t.right.status) = (Some(5), Some(0));
    t.right.connected = false;
    events.set_telemetry(t);
    assert!(!events.battery_low());
}

#[cfg(test)]
#[test]
fn battery_subscription_matches_the_compiled_manifest() {
    let events = Events::new();
    let mut config = Configuration::new();
    let mut bytes = [0; MAX_CHUNK];
    let (reply, _) = handle(
        Request::WatchBattery { on: true },
        &mut config,
        &events,
        &crate::NoPlatform,
        &mut bytes,
    );
    let mut t = keyboard_links::Telemetry::new();
    t.left.level = Some(50);
    events.set_telemetry(t);
    if keyboards::BOARD.features.battery {
        assert_eq!(reply, Response::Done);
        assert!(matches!(
            events.take_config_event(),
            Some(protocol::Event::Battery(_))
        ));
    } else {
        assert_eq!(reply, Response::Rejected(Reason::Unsupported));
        assert_eq!(events.take_config_event(), None);
    }
    if keyboards::BOARD.features.battery {
        t.left.connected = true;
        t.left.level = None;
        t.right.level = Some(72);
        events.set_telemetry(t);
        let Some(protocol::Event::Battery([left, right])) = events.take_config_event() else {
            panic!("missing battery update");
        };
        assert!(left.connected);
        assert_eq!((left.level, right.level), (None, Some(72)));
        events.set_telemetry(t);
        assert_eq!(events.take_config_event(), None);
    }
    t.left.level = Some(49);
    events.set_telemetry(t);
    events.set_configured(false);
    assert_eq!(events.take_config_event(), None);
    t.left.level = Some(48);
    events.set_telemetry(t);
    assert_eq!(events.take_config_event(), None);
}

#[test]
fn overlay_reports_coalesce_taps_and_hold_state_only_for_active_subscribers() {
    use keyboard_engine::keyboard::Output;
    let events = Events::new();
    let tap = Output::Overlay {
        toggle: true,
        held: false,
    };
    events.output(tap);
    assert_eq!(events.take_config_event(), None);
    events.watch_keys(true);
    assert!(matches!(
        events.take_config_event(),
        Some(protocol::Event::Keys(_))
    ));
    events.output(tap);
    events.output(Output::Overlay {
        toggle: false,
        held: true,
    });
    assert_eq!(
        events.take_config_event(),
        Some(protocol::Event::Overlay {
            toggle: true,
            held: true
        })
    );
    events.output(tap);
    events.output(tap);
    assert_eq!(
        events.take_config_event(),
        Some(protocol::Event::Overlay {
            toggle: false,
            held: false
        })
    );
    events.output(tap);
    events.watch_keys(false);
    assert_eq!(events.take_config_event(), None);
}

#[test]
fn live_reports_match_every_switch_on_the_compiled_board() {
    let board = &keyboards::BOARD;
    let events = Events::new();
    events.watch_keys(true);
    let up = protocol::Event::Keys([0; protocol::KEY_BYTES]);
    assert_eq!(events.take_config_event(), Some(up));
    for key in board.keys {
        let mut rows = [0; keyboard_engine::geometry::ROWS];
        rows[usize::from(key.row)] = 1 << key.column;
        events.scan_rows(rows, &mut || {});
        let (byte, mask) = protocol::key_bit(board.rows, board.columns, board.index(key)).unwrap();
        let mut expected = [0; protocol::KEY_BYTES];
        expected[byte] = mask;
        assert_eq!(
            events.take_config_event(),
            Some(protocol::Event::Keys(expected))
        );
        events.scan_rows([0; keyboard_engine::geometry::ROWS], &mut || {});
        assert_eq!(events.take_config_event(), Some(up));
    }
}

#[cfg(all(test, feature = "radio-trial", feature = "loader-key"))]
#[test]
fn bluetooth_key_interrupts_stalled_live_reports_without_a_host_read() {
    use core::{future::pending, pin::pin, task::Poll};
    use embassy_futures::poll_once;

    let events = Events::new();
    events.set_configured(true);
    let mut rows = [0; keyboard_engine::geometry::ROWS];
    let pos = (0..keyboard_engine::geometry::POSITIONS)
        .find(|&pos| events.keyboard.borrow().is_pairing_key(pos))
        .unwrap();
    rows[pos / keyboards::BOARD.columns as usize] = 1 << (pos % keyboards::BOARD.columns as usize);
    assert!(events.take_config_event().is_some());
    let mut send = pin!(live_write(&events, pending()));
    assert!(poll_once(send.as_mut()).is_pending());
    events.notify_layer(2);
    assert!(poll_once(send.as_mut()).is_pending());
    events.wired_sample(rows);
    events.scan_rows(rows, &mut || {});
    assert!(events.maintenance.pair_requested.get());
    assert!(matches!(poll_once(send.as_mut()), Poll::Ready(Ok(false))));
    assert!(events.config_wake.signaled());
    assert_eq!(events.take_config_event(), Some(protocol::Event::Layer(2)));
}

#[cfg(all(has_battery, feature = "voltage"))]
#[test]
fn voltage_events_report_the_latest_sample_on_subscribe_change_and_loss() {
    use protocol::Event::Voltage;
    let events = Events::new();
    let mut t = keyboard_links::Telemetry::new();
    t.left.connected = true;
    t.left.level = Some(89);
    t.left.millivolts = 3972;
    events.set_telemetry(t);
    assert_eq!(events.take_config_event(), None);
    events.watch(Some(crate::Watch::Telemetry));
    assert_eq!(events.take_config_event(), Some(Voltage([3972, 0])));
    events.set_telemetry(t);
    assert_eq!(events.take_config_event(), None);
    for mv in [3978, 3984] {
        t.left.millivolts = mv;
        events.set_telemetry(t);
    }
    assert_eq!(events.take_config_event(), Some(Voltage([3984, 0])));
    assert_eq!(events.take_config_event(), None);
    events.set_telemetry(Default::default());
    assert!(matches!(
        events.take_config_event(),
        Some(protocol::Event::Telemetry(_))
    ));
    assert_eq!(events.take_config_event(), Some(Voltage([0, 0])));
    events.set_telemetry(t);
    events.watch(None);
    assert_eq!(events.take_config_event(), None);
}

#[test]
fn telemetry_subscription_tracks_link_only_changes_without_polling() {
    let events = Events::new();
    let mut config = Configuration::new();
    let mut request = |request| {
        let mut bytes = [0; MAX_CHUNK];
        let reply = handle(
            request,
            &mut config,
            &events,
            &crate::NoPlatform,
            &mut bytes,
        )
        .0;
        if keyboards::BOARD.features.battery {
            assert_eq!(reply, Response::Done);
        } else {
            assert_eq!(reply, Response::Rejected(Reason::Unsupported));
        }
    };
    let mut t = keyboard_links::Telemetry::new();
    t.left.connected = true;
    t.left.level = Some(80);
    events.set_telemetry(t);
    request(Request::WatchBattery { on: true });
    use protocol::Link;
    t.left.link = Link::Radio;
    events.set_telemetry(t);
    assert_eq!(events.take_config_event(), None);
    request(Request::WatchTelemetry { on: true });
    for link in [Link::Cable, Link::Radio, Link::Bluetooth] {
        t.left.link = link;
        events.set_telemetry(t);
        assert_eq!(
            events.take_config_event(),
            keyboards::BOARD
                .features
                .battery
                .then(|| protocol::Event::Telemetry(protocol::Side::telemetry(t)))
        );
        events.set_telemetry(t);
        assert_eq!(events.take_config_event(), None);
    }
    t.left.level = Some(81);
    events.set_telemetry(t);
    request(Request::WatchTelemetry { on: false });
    assert_eq!(events.take_config_event(), None);
    t.left.level = Some(82);
    events.set_telemetry(t);
    assert_eq!(events.take_config_event(), None);
}
