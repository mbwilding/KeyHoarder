//! Whole settings over HID as a [`Model`], and the versioned record used for backups.

use crate::{Client, Device, Error, Result, Transport};
use config_protocol::Table;
use keyboard_settings::{
    LAYER_NAME_BYTES, LAYER_NAMES_COUNT, MAX_RECORD, Model, Schema, table_sizes,
};

impl Device {
    pub fn matching_board(&self) -> Option<&'static keyboards::Keyboard> {
        let board = keyboards::find(&self.vendor, &self.model)?;
        (self.protocol == config_protocol::VERSION
            && (self.rows, self.columns) == (board.rows, board.columns)
            && usize::from(self.layers) == LAYER_NAMES_COUNT
            && usize::from(self.layer_name_bytes) == LAYER_NAME_BYTES
            && self.tables.map(usize::from) == table_sizes(board))
        .then_some(board)
    }
}

fn words(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| u16::from_le_bytes(*w))
        .collect()
}

pub fn apply_table(
    model: &mut Model,
    table: Table,
    offset: usize,
    data: &[u8],
) -> std::result::Result<(), keyboard_settings::Rejected> {
    if !offset.is_multiple_of(table.unit())
        || !data.len().is_multiple_of(table.unit())
        || offset
            .checked_add(data.len())
            .is_none_or(|end| end > table_sizes(model.board())[table as usize])
    {
        return Err(keyboard_settings::Rejected);
    }
    match table {
        Table::MultiActions => model.set_multi_actions(offset / 2, &words(data)),
        Table::Keys => model.set_keys(offset / 2, &words(data)),
        Table::Chords => model.set_chord_words(offset / 2, &words(data)),
        Table::Macros => model.set_macros(offset, data),
        Table::Palette => model.set_palette(offset, data),
        Table::Colors => model.set_colors(offset, data),
    }
}

fn check<T: Transport>(
    client: &mut Client<T>,
    device: &Device,
    schema: Schema,
) -> Result<Vec<(u16, crate::Scalar)>> {
    let scalars: Vec<_> = (0..device.scalars)
        .zip(client.scalars(device.scalars)?)
        .filter(|(_, s)| !crate::retired_scalar(&s.name, s.min, s.max))
        .collect();
    if scalars.len() != schema.fields().len() {
        return Err(Error::Unexpected);
    }
    for (index, (_, scalar)) in scalars.iter().enumerate() {
        if schema.info(index) != Some((&scalar.name, scalar.min, scalar.max)) {
            return Err(Error::Unexpected);
        }
    }
    Ok(scalars)
}

pub fn read_model<T: Transport>(client: &mut Client<T>) -> Result<Model> {
    let device = client.describe()?;
    let board = device.matching_board().ok_or(Error::Unexpected)?;
    let mut model = Model::for_board(board);
    let scalars = check(client, &device, model.schema())?;
    for table in WRITE_ORDER {
        let data = client.read_table(table, device.table_len(table))?;
        apply_table(&mut model, table, 0, &data).map_err(|_| Error::Malformed)?;
    }
    for (index, (_, scalar)) in scalars.iter().enumerate() {
        model
            .set_scalar(index, scalar.value)
            .map_err(|_| Error::Malformed)?;
    }
    if board.features.lighting {
        model
            .set_mode(client.mode()?)
            .map_err(|_| Error::Malformed)?;
    }
    for layer in 0..LAYER_NAMES_COUNT {
        let name = client.layer_name(layer as u8)?;
        model
            .set_layer_name(layer, &name)
            .map_err(|_| Error::Malformed)?;
    }
    model.set_default_layer(client.default_layer()?.into());
    model.set_keyscan(client.keyscan()?);
    while model.remap_step() {}
    Ok(model)
}

pub const WRITE_ORDER: [Table; 6] = [
    Table::MultiActions,
    Table::Keys,
    Table::Chords,
    Table::Macros,
    Table::Palette,
    Table::Colors,
];

pub fn table_data(model: &Model, table: Table) -> Vec<u8> {
    let bytes = |w: &[u16]| w.iter().flat_map(|v| v.to_le_bytes()).collect();
    match table {
        Table::MultiActions => bytes(model.multi_actions()),
        Table::Keys => (0..model.key_count())
            .flat_map(|i| model.key(i).unwrap().to_le_bytes())
            .collect(),
        Table::Chords => bytes(model.chords()),
        Table::Macros => model.macros().to_vec(),
        Table::Palette => model.palette().to_vec(),
        Table::Colors => model.colors().unpack().collect(),
    }
}

pub fn write_model<T: Transport>(client: &mut Client<T>, model: &Model) -> Result<()> {
    let device = client.describe()?;
    let board = device.matching_board().ok_or(Error::Unexpected)?;
    if board != model.board() {
        return Err(Error::Unexpected);
    }
    let scalars = check(client, &device, model.schema())?;
    for table in WRITE_ORDER {
        client.write_table(table, &table_data(model, table))?;
    }
    for (index, (wire, _)) in scalars.into_iter().enumerate() {
        client.write_scalar(wire, model.scalar(index).ok_or(Error::Unexpected)?)?;
    }
    if board.features.lighting {
        client.write_mode(model.mode())?;
    }
    for layer in 0..LAYER_NAMES_COUNT {
        client.write_layer_name(layer as u8, model.layer_name(layer).unwrap_or(""))?;
    }
    client.write_default_layer(model.default_layer().min(u16::from(u8::MAX)) as u8)?;
    client.write_keyscan(model.keyscan())?;
    Ok(())
}

pub fn record(model: &Model) -> Result<Vec<u8>> {
    let mut out = vec![0; MAX_RECORD];
    let len = model
        .encode_record(&mut out)
        .map_err(|_| Error::Malformed)?;
    out.truncate(len);
    Ok(out)
}
