//! The serial installer and HID restore share a tab scoped snapshot.
use crate::{Target, workflow};
use config_client::model::{WRITE_ORDER as TABLES, record, table_data};
use config_protocol::{self as protocol, MAX_CHUNK, MAX_MESSAGE, Request, Response, SaveState};
use keyboard_settings::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, MAX_RECORD, Model};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Scanners,
    Loader,
    Programming,
    Restore,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub phase: Phase,
    artifact: String,
    bundle: [u8; 32],
    #[serde(default)]
    local: Option<[u8; 32]>,
    chip: [u32; 2],
    settings: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Resume {
    InterruptedComponents,
    SelectFiles,
    InterruptedProgramming,
    Reconnect,
}

impl Pending {
    pub fn resume(&self) -> Resume {
        match self.phase {
            Phase::Scanners => Resume::InterruptedComponents,
            Phase::Loader => Resume::SelectFiles,
            Phase::Programming => Resume::InterruptedProgramming,
            Phase::Restore => Resume::Reconnect,
        }
    }

    pub fn can_restore(&self, target: Target) -> bool {
        self.target() == Some(target) && self.phase == Phase::Restore
    }

    pub fn new(target: Target, chip: [u32; 2], model: &Model) -> Result<Self, String> {
        Ok(Self {
            phase: Phase::Scanners,
            artifact: target.firmware.artifact.into(),
            bundle: [0; 32],
            local: None,
            chip,
            settings: record(model).map_err(|e| e.to_string())?,
        })
    }
    pub(crate) fn bind(&mut self, package: &crate::Package) {
        self.bundle = package.digest();
        self.local = package.local().then_some(package.digest());
    }
    pub fn needs_files(&self) -> bool {
        self.local.is_some()
    }
    pub fn matches(&self, package: &crate::Package) -> bool {
        self.artifact == package.target().firmware.artifact
            && self.local.unwrap_or(self.bundle) == package.digest()
    }
    pub fn target(&self) -> Option<Target> {
        crate::targets().find(|t| {
            workflow::plan(*t).restore
                && workflow::compatible(*t)
                && t.firmware.artifact == self.artifact
        })
    }

    pub fn decode(json: &str) -> Option<Self> {
        if json.len() > MAX_RECORD * 5 + 512 {
            return None;
        }
        let pending: Self = serde_json::from_str(json).ok()?;
        let target = pending.target()?;
        if matches!(pending.chip, [0, 0] | [u32::MAX, u32::MAX])
            || pending.settings.is_empty()
            || pending.settings.len() > MAX_RECORD
        {
            return None;
        }
        let mut model = Model::decode_record_for(target.keyboard, &pending.settings).ok()?;
        while model.remap_step() {}
        (record(&model).ok()? == pending.settings).then_some(pending)
    }
}

type ResultBytes = Result<Vec<u8>, String>;

pub async fn restore(
    pending: &Pending,
    mut exchange: impl AsyncFnMut(Vec<u8>, u32) -> ResultBytes,
) -> Result<(), String> {
    if pending.phase != Phase::Restore {
        return Err("The Neuron installation is incomplete.".into());
    }
    let target = pending.target().ok_or("Unknown restore target.")?;
    let board = target.keyboard;
    let mut model = Model::decode_record_for(board, &pending.settings)
        .map_err(|_| "Invalid temporary settings.")?;
    while model.remap_step() {}
    let schema = model.schema();
    let tables = TABLES.map(|table| (table, table_data(&model, table)));
    let mut buf = [0; MAX_MESSAGE];
    let mut call = async |request: Request<'_>| {
        let message =
            protocol::encode(&request, &mut buf).ok_or("Could not encode the restore request.")?;
        let timeout = if request == Request::Save {
            15_000
        } else {
            2_000
        };
        exchange(message.to_vec(), timeout).await
    };

    let description = call(Request::Describe).await?;
    let Some(Response::Description(d)) = protocol::decode(&description) else {
        return Err("The reconnected keyboard did not identify itself.".into());
    };
    if d.chip_id != Some(pending.chip)
        || (d.vendor, d.model, d.board) != (board.vendor, board.model, target.firmware.board)
    {
        return Err(
            "Choose the same keyboard used for installation. No settings were written.".into(),
        );
    }
    if d.protocol != protocol::VERSION
        || (d.rows, d.columns) != (board.rows, board.columns)
        || usize::from(d.layers) != LAYER_NAMES_COUNT
        || usize::from(d.layer_name_bytes) != LAYER_NAME_BYTES
        || usize::from(d.scalars) != schema.fields().len()
        || tables
            .iter()
            .any(|(table, bytes)| usize::from(d.tables[*table as usize]) != bytes.len())
    {
        return Err("The settings layout has changed. Automatic restore stopped.".into());
    }
    let status = call(Request::SaveStatus).await?;
    let existing = match protocol::decode(&status) {
        Some(Response::Save(SaveState::Ready)) => None,
        Some(Response::Save(state @ (SaveState::Saved | SaveState::Loaded))) => Some(state),
        _ => return Err("The keyboard is not ready to save. Reconnect and try again.".into()),
    };

    let mut check = async |request: Request<'_>, reply: Response<'_>| -> Result<(), String> {
        let response = call(request).await?;
        if protocol::decode(&response) != Some(reply) {
            let message = if existing.is_some() {
                "This keyboard already has different saved settings. Automatic restore left them untouched."
            } else {
                "The keyboard did not confirm the expected settings. Reconnect and try again."
            };
            return Err(message.into());
        }
        Ok(())
    };
    for index in 0..d.scalars {
        let (name, min, max) = schema.info(index.into()).unwrap();
        check(
            Request::ScalarInfo { index },
            Response::ScalarInfo { name, min, max },
        )
        .await?;
    }
    let mut fields = Vec::new();
    for &(table, ref bytes) in &tables {
        for (i, data) in bytes.chunks(MAX_CHUNK).enumerate() {
            let offset = (i * MAX_CHUNK) as u16;
            fields.push((
                Request::WriteTable {
                    table,
                    offset,
                    data,
                },
                Request::ReadTable {
                    table,
                    offset,
                    len: data.len() as u16,
                },
                Response::Table(data),
            ));
        }
    }
    for index in 0..d.scalars {
        let value = schema.fields()[usize::from(index)].get(model.settings());
        fields.push((
            Request::WriteScalar { index, value },
            Request::ReadScalar { index },
            Response::Scalar(value),
        ));
    }
    for layer in 0..d.layers {
        let name = model.layer_name(layer.into()).unwrap_or("");
        fields.push((
            Request::WriteLayerName { layer, name },
            Request::ReadLayerName { layer },
            Response::LayerName(name),
        ));
    }
    let mode = model.mode();
    let layer = model.default_layer() as u8;
    let interval = model.keyscan();
    fields.extend([
        (
            Request::WriteMode { mode },
            Request::ReadMode,
            Response::Mode(mode),
        ),
        (
            Request::WriteDefaultLayer { layer },
            Request::ReadDefaultLayer,
            Response::DefaultLayer(layer),
        ),
        (
            Request::WriteKeyscan { interval },
            Request::ReadKeyscan,
            Response::Keyscan(interval),
        ),
    ]);
    if existing.is_none() {
        for &(write, _, _) in &fields {
            check(write, Response::Done).await?;
        }
        for &(_, read, reply) in &fields {
            check(read, reply).await?;
        }
        check(Request::Save, Response::Save(SaveState::Saved)).await?;
    }
    for (_, read, reply) in fields {
        check(read, reply).await?;
    }
    check(
        Request::SaveStatus,
        Response::Save(existing.unwrap_or(SaveState::Saved)),
    )
    .await
}
