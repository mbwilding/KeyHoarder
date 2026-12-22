//! Whole settings over HID as a [`Model`], and the versioned record used for backups.

use crate::{Client, Device, Error, Result, Transport};
use config_protocol::Table;
use keyboard_settings::{LAYER_NAMES_COUNT, MAX_RECORD, Model};

const TABLES: [(Table, usize); 6] = [
    (Table::MultiActions, 774 * 2),
    (Table::Keys, 800 * 2),
    (Table::Chords, 289 * 2),
    (Table::Macros, 2048),
    (Table::Palette, 64),
    (Table::Colors, 1780),
];

fn words(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| u16::from_le_bytes(*w))
        .collect()
}

fn check<T: Transport>(
    client: &mut Client<T>,
    device: &Device,
) -> Result<Vec<(u16, crate::Scalar)>> {
    if device.tables != [1600, 1548, 578, 2048, 64, 1780] {
        return Err(Error::Unexpected);
    }
    let scalars: Vec<_> = (0..device.scalars)
        .zip(client.scalars(device.scalars)?)
        .filter(|(_, s)| !crate::retired_scalar(&s.name, s.min, s.max))
        .collect();
    if scalars.len() != Model::scalar_count() {
        return Err(Error::Unexpected);
    }
    for (index, (_, scalar)) in scalars.iter().enumerate() {
        if Model::scalar_info(index) != Some((&scalar.name, scalar.min, scalar.max)) {
            return Err(Error::Unexpected);
        }
    }
    Ok(scalars)
}

pub fn read_model<T: Transport>(client: &mut Client<T>) -> Result<Model> {
    let device = client.describe()?;
    let scalars = check(client, &device)?;
    let mut model = Model::default();
    let reject = |_: &str| Error::Malformed;
    for (table, len) in TABLES {
        let data = client.read_table(table, len)?;
        let result = match table {
            Table::MultiActions => model.set_multi_actions(0, &words(&data)),
            Table::Keys => model.set_keys(0, &words(&data)),
            Table::Chords => model.set_chord_words(0, &words(&data)),
            Table::Macros => model.set_macros(0, &data),
            Table::Palette => model.set_palette(0, &data),
            Table::Colors => model.set_colors(0, &data),
        };
        result.map_err(|_| reject("table"))?;
    }
    for (index, (_, scalar)) in scalars.iter().enumerate() {
        model
            .set_scalar(index, scalar.value)
            .map_err(|_| reject(&scalar.name))?;
    }
    model.set_mode(client.mode()?).map_err(|_| reject("mode"))?;
    for layer in 0..LAYER_NAMES_COUNT {
        let name = client.layer_name(layer as u8)?;
        model
            .set_layer_name(layer, &name)
            .map_err(|_| reject("layer name"))?;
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

pub fn table_data(model: &Model, table: Table, positions: usize) -> Vec<u8> {
    let bytes = |w: &[u16]| w.iter().flat_map(|v| v.to_le_bytes()).collect();
    match table {
        Table::MultiActions => bytes(model.multi_actions()),
        Table::Keys => (0..positions)
            .flat_map(|i| model.key(i).unwrap_or(0).to_le_bytes())
            .collect(),
        Table::Chords => bytes(model.chords()),
        Table::Macros => model.macros().to_vec(),
        Table::Palette => model.palette().to_vec(),
        Table::Colors => model.colors().unpack().to_vec(),
    }
}

pub fn write_model<T: Transport>(client: &mut Client<T>, model: &Model) -> Result<()> {
    let device = client.describe()?;
    let scalars = check(client, &device)?;
    let len = device.tables[Table::Keys as usize] as usize / 2;
    for table in WRITE_ORDER {
        client.write_table(table, &table_data(model, table, len))?;
    }
    for (index, (wire, _)) in scalars.into_iter().enumerate() {
        client.write_scalar(wire, model.scalar(index).ok_or(Error::Unexpected)?)?;
    }
    client.write_mode(model.mode())?;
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
