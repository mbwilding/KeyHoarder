//! Writes the synthetic settings fixture for `cargo xtask alarm --first-save`: configuration
//! request frames, the reply frames the firmware must send and the saved settings region.

use config_protocol::{self as protocol, MAX_CHUNK, MAX_MESSAGE, Request, Response, Table};
use embedded_storage_async::nor_flash::{ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use keyboard_settings::{LAYER_NAMES_COUNT, MAX_RECORD, Model};
use std::{env, fs};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const PAGE: usize = 4096;
/// The two slot settings region the Neuron uses at 0x6F000, as a flat image.
const REGION: settings_store::Layout = settings_store::Layout {
    base: 0,
    slot_size: 3 * PAGE as u32,
};
/// Upload order: multi-action entries before keys so aliases resolve, as the configuration client does.
const TABLES: [(Table, usize); 6] = [
    (Table::MultiActions, 774 * 2),
    (Table::Keys, 800 * 2),
    (Table::Combos, 289 * 2),
    (Table::Macros, 2048),
    (Table::Palette, 64),
    (Table::Colors, 1780),
];
const SCALARS: [(&str, u16); 6] = [
    ("led.brightness", 42),
    ("led.brightnessUG", 200),
    ("combos.window", 40),
    ("capsword.timeout", 3000),
    ("taphold.hold", 300),
    ("mouse.speed", 3),
];
const NAMES: [&str; 3] = ["Base", "Symbols", "Gaming"];

struct Region(Vec<u8>);

impl ErrorType for Region {
    type Error = NorFlashErrorKind;
}

impl ReadNorFlash for Region {
    const READ_SIZE: usize = 1;
    async fn read(
        &mut self,
        offset: u32,
        bytes: &mut [u8],
    ) -> std::result::Result<(), Self::Error> {
        let at = offset as usize;
        bytes.copy_from_slice(&self.0[at..at + bytes.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        self.0.len()
    }
}

impl NorFlash for Region {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE;
    async fn erase(&mut self, from: u32, to: u32) -> std::result::Result<(), Self::Error> {
        self.0[from as usize..to as usize].fill(0xff);
        Ok(())
    }
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> std::result::Result<(), Self::Error> {
        let at = offset as usize;
        for (dst, src) in self.0[at..at + bytes.len()].iter_mut().zip(bytes) {
            *dst &= src;
        }
        Ok(())
    }
}

fn record(model: &Model) -> Result<Vec<u8>> {
    let mut record = vec![0; MAX_RECORD];
    let len = model
        .encode_record(&mut record)
        .map_err(|_| "record too large")?;
    record.truncate(len);
    Ok(record)
}

/// The record the firmware would save for `model`, written into slot A of a blank region.
fn region(model: &Model) -> Result<Vec<u8>> {
    let mut flash = Region(vec![0xff; 6 * PAGE]);
    embassy_futures::block_on(settings_store::save(
        &mut flash,
        REGION,
        None,
        &record(model)?,
    ))
    .map_err(|_| "record does not fit")?;
    Ok(flash.0)
}

fn words(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|w| u16::from_le_bytes(*w))
        .collect()
}

fn table(model: &Model, table: Table) -> Vec<u8> {
    let bytes = |w: &[u16]| w.iter().flat_map(|v| v.to_le_bytes()).collect();
    match table {
        Table::Keys => bytes(
            &(0..800)
                .map(|i| model.key(i).unwrap_or(0))
                .collect::<Vec<_>>(),
        ),
        Table::MultiActions => bytes(model.multi_actions()),
        Table::Combos => bytes(model.combos()),
        Table::Macros => model.macros().to_vec(),
        Table::Palette => model.palette().to_vec(),
        Table::Colors => model.colors().to_vec(),
    }
}

/// A profile that differs from the defaults in keys, lighting, scalars and layer names.
fn profile() -> Result<Model> {
    let mut model = Model::default();
    let reject = |what: &'static str| move |_| what;
    let keys: Vec<u16> = (0..80).map(|i| 4 + (i % 26)).collect();
    model.set_keys(80, &keys).map_err(reject("keys"))?;
    let palette: Vec<u8> = (0..64).map(|i| (i * 37 + 11) as u8).collect();
    model.set_palette(0, &palette).map_err(reject("palette"))?;
    let colors: Vec<u8> = (0..1780)
        .map(|i| (((i * 7) % 16) | (((i * 3) % 16) << 4)) as u8)
        .collect();
    model.set_colors(0, &colors).map_err(reject("colours"))?;
    for (name, value) in SCALARS {
        let index = (0..Model::scalar_count())
            .find(|&i| Model::scalar_info(i).is_some_and(|info| info.0 == name))
            .ok_or("missing scalar")?;
        model.set_scalar(index, value).map_err(reject("scalar"))?;
    }
    for (layer, name) in NAMES.into_iter().enumerate() {
        model.set_layer_name(layer, name).map_err(reject("name"))?;
    }
    while model.remap_step() {}
    Ok(model)
}

/// Every write a full restore sends for `model`, in order.
fn upload(model: &Model) -> Vec<(Table, u16, Vec<u8>)> {
    TABLES
        .iter()
        .flat_map(|&(t, len)| {
            let data = table(model, t);
            assert_eq!(data.len(), len);
            data.chunks(MAX_CHUNK)
                .enumerate()
                .map(|(i, chunk)| (t, (i * MAX_CHUNK) as u16, chunk.to_vec()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Applies a write the way the firmware's configuration handler does.
fn apply(model: &mut Model, request: &Request<'_>) -> Result<()> {
    let result = match *request {
        Request::WriteTable {
            table,
            offset,
            data,
        } => {
            let offset = usize::from(offset);
            match table {
                Table::Keys => model.set_keys(offset / 2, &words(data)),
                Table::MultiActions => model.set_multi_actions(offset / 2, &words(data)),
                Table::Combos => model.set_combo_words(offset / 2, &words(data)),
                Table::Macros => model.set_macros(offset, data),
                Table::Palette => model.set_palette(offset, data),
                Table::Colors => model.set_colors(offset, data),
            }
        }
        Request::WriteScalar { index, value } => model.set_scalar(usize::from(index), value),
        Request::WriteMode { mode } => model.set_mode(mode),
        Request::WriteLayerName { layer, name } => model.set_layer_name(usize::from(layer), name),
        _ => return Err("not a write".into()),
    };
    result.map_err(|_| "write rejected")?;
    while model.remap_step() {}
    Ok(())
}

fn reply(model: &Model, request: &Request<'_>) -> Result<Vec<u8>> {
    let mut buf = [0; MAX_MESSAGE];
    let bytes;
    let name;
    let response = match *request {
        Request::ReadTable {
            table: t,
            offset,
            len,
        } => {
            let start = usize::from(offset);
            bytes = table(model, t)[start..start + usize::from(len)].to_vec();
            Response::Table(&bytes)
        }
        Request::ReadScalar { index } => {
            Response::Scalar(model.scalar(usize::from(index)).ok_or("scalar")?)
        }
        Request::ReadMode => Response::Mode(model.mode()),
        Request::ReadLayerName { layer } => {
            name = model
                .layer_name(usize::from(layer))
                .ok_or("name")?
                .to_owned();
            Response::LayerName(&name)
        }
        _ => return Err("not a query".into()),
    };
    Ok(protocol::encode(&response, &mut buf)
        .ok_or("reply too large")?
        .to_vec())
}

struct Frames {
    next: u16,
    requests: Vec<u8>,
    replies: Vec<u8>,
}

impl Frames {
    fn push(&mut self, request: &Request<'_>, reply: &[u8]) -> Result<()> {
        self.next += 1;
        let mut buf = [0; MAX_MESSAGE];
        let message = protocol::encode(request, &mut buf).ok_or("request too large")?;
        self.requests
            .extend(protocol::frames(self.next, false, message).flatten());
        self.replies
            .extend(protocol::frames(self.next, false, reply).flatten());
        Ok(())
    }
}

fn queries() -> Vec<Request<'static>> {
    let mut queries: Vec<Request<'static>> = TABLES
        .iter()
        .flat_map(|&(table, len)| {
            (0..len)
                .step_by(MAX_CHUNK)
                .map(move |offset| Request::ReadTable {
                    table,
                    offset: offset as u16,
                    len: (len - offset).min(MAX_CHUNK) as u16,
                })
        })
        .collect();
    queries.extend((0..Model::scalar_count()).map(|index| Request::ReadScalar {
        index: index as u16,
    }));
    queries.push(Request::ReadMode);
    queries
        .extend((0..LAYER_NAMES_COUNT).map(|layer| Request::ReadLayerName { layer: layer as u8 }));
    queries
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [dest] = args.as_slice() else {
        return Err("expected <fixture file>".into());
    };
    let target = profile()?;
    let mut mirror = Model::default();
    let mut done = [0; MAX_MESSAGE];
    let done = protocol::encode(&Response::Done, &mut done)
        .ok_or("reply too large")?
        .to_vec();
    let mut writes = Frames {
        next: 0,
        requests: Vec::new(),
        replies: Vec::new(),
    };
    let tables = upload(&target);
    let mut requests: Vec<Request<'_>> = tables
        .iter()
        .map(|(table, offset, data)| Request::WriteTable {
            table: *table,
            offset: *offset,
            data,
        })
        .collect();
    requests.extend(
        (0..Model::scalar_count()).map(|index| Request::WriteScalar {
            index: index as u16,
            value: target.scalar(index).unwrap_or(0),
        }),
    );
    requests.push(Request::WriteMode {
        mode: target.mode(),
    });
    let names: Vec<String> = (0..LAYER_NAMES_COUNT)
        .map(|layer| target.layer_name(layer).unwrap_or("").to_owned())
        .collect();
    requests.extend(
        names
            .iter()
            .enumerate()
            .map(|(layer, name)| Request::WriteLayerName {
                layer: layer as u8,
                name,
            }),
    );
    for request in &requests {
        apply(&mut mirror, request)?;
        writes.push(request, &done)?;
    }
    let saved = region(&mirror)?;
    let decoded = Model::decode_record(&record(&mirror)?).map_err(|_| "record does not decode")?;
    let mut defaults = Model::default();
    while defaults.remap_step() {}
    let frames = || Frames {
        next: writes.next,
        requests: Vec::new(),
        replies: Vec::new(),
    };
    let (mut profile, mut fresh) = (frames(), frames());
    for query in queries() {
        let expected = reply(&mirror, &query)?;
        if reply(&target, &query)? != expected || reply(&decoded, &query)? != expected {
            return Err(format!("{query:?} differs after upload or reload").into());
        }
        profile.push(&query, &expected)?;
        fresh.push(&query, &reply(&defaults, &query)?)?;
    }
    if profile.replies == fresh.replies {
        return Err("the profile matches the defaults".into());
    }
    let mut fixture = Vec::new();
    for bytes in [
        writes.requests,
        writes.replies,
        profile.requests,
        profile.replies,
        saved,
        fresh.replies,
        region(&defaults)?,
    ] {
        if bytes.len() > 32768 {
            return Err("fixture too large".into());
        }
        fixture.extend((bytes.len() as u32).to_le_bytes());
        fixture.extend(bytes);
    }
    fs::write(dest, fixture)?;
    Ok(())
}
