#![forbid(unsafe_code)]

//! Host side of the configuration protocol. [`Session`] is IO free so browsers and desktops can
//! drive it their own way. [`Client`] drives it over a blocking [`Transport`].

use config_protocol::{
    self as protocol, Assembler, Event, LoaderState, LoaderStep, MAX_CHUNK, MAX_MESSAGE, REPORT,
    Reason, Request, Response, SaveState, Table,
};
use std::{fmt, io, time::Duration};

pub fn gatt_uuid(id: u16) -> String {
    let hex = format!("{:032x}", config_protocol::gatt::uuid(id));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
pub mod hid;
#[cfg(target_os = "linux")]
pub mod hidraw;
#[cfg(feature = "model")]
pub mod model;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Timeout,
    Malformed,
    Rejected(Reason),
    Unexpected,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "HID transport: {e}"),
            Self::Timeout => f.write_str("the keyboard did not answer in time"),
            Self::Malformed => f.write_str("malformed reply"),
            Self::Rejected(reason) => write!(f, "the keyboard rejected the request: {reason:?}"),
            Self::Unexpected => f.write_str("unexpected reply"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub enum Incoming {
    Progress { id: u16, done: usize, total: usize },
    Reply { id: u16, bytes: Vec<u8> },
    Event(Event),
}

#[derive(Default)]
pub struct Session {
    next: u16,
    record: Option<RecordStream>,
    assembler: Assembler<MAX_MESSAGE>,
    ble_events: Assembler<32>,
}

struct RecordStream {
    id: u16,
    total: Option<u16>,
    data: Vec<u8>,
}

impl Session {
    fn next_id(&mut self, message: &[u8]) -> Result<u16> {
        if message.len() > MAX_MESSAGE {
            return Err(Error::Malformed);
        }
        self.next = self.next.wrapping_add(1).max(1);
        self.record = matches!(
            protocol::decode::<Request<'_>>(message),
            Some(Request::ReadRecord)
        )
        .then(|| RecordStream {
            id: self.next,
            total: None,
            data: Vec::new(),
        });
        Ok(self.next)
    }

    /// Encodes a request into frames under a fresh ID.
    pub fn frames(&mut self, request: &Request<'_>) -> Result<(u16, Vec<[u8; REPORT]>)> {
        let mut buf = [0u8; MAX_MESSAGE];
        let message = protocol::encode(request, &mut buf).ok_or(Error::Malformed)?;
        self.frames_raw(message)
    }

    /// Frames an already encoded request under a fresh ID.
    pub fn frames_raw(&mut self, message: &[u8]) -> Result<(u16, Vec<[u8; REPORT]>)> {
        let id = self.next_id(message)?;
        Ok((id, protocol::frames(id, false, message).collect()))
    }

    pub fn transport_frames(
        &mut self,
        bluetooth: bool,
        message: &[u8],
    ) -> Result<(u16, Vec<[u8; REPORT]>)> {
        if !bluetooth {
            return self.frames_raw(message);
        }
        let (id, frames) = self.bluetooth_frames_raw(message)?;
        Ok((
            id,
            frames
                .into_iter()
                .map(|bytes| {
                    let mut frame = [0; REPORT];
                    frame[..protocol::BLE_REPORT].copy_from_slice(&bytes);
                    frame
                })
                .collect(),
        ))
    }
    pub fn transport_accept(&mut self, bluetooth: bool, frame: &[u8]) -> Option<Incoming> {
        if bluetooth {
            self.accept_bluetooth(frame.get(..protocol::BLE_REPORT)?)
        } else {
            self.accept(frame)
        }
    }
    pub fn bluetooth_frames_raw(
        &mut self,
        message: &[u8],
    ) -> Result<(u16, Vec<[u8; protocol::BLE_REPORT]>)> {
        let id = self.next_id(message)?;
        Ok((id, protocol::bluetooth_frames(id, false, message).collect()))
    }

    pub fn accept_bluetooth(&mut self, frame: &[u8]) -> Option<Incoming> {
        let message = if frame.first()? & protocol::EVENT != 0 {
            self.ble_events.push_bluetooth(frame)
        } else {
            self.assembler.push_bluetooth(frame)
        };
        Self::incoming(&mut self.record, message.ok()??)
    }

    pub fn accept(&mut self, frame: &[u8]) -> Option<Incoming> {
        Self::incoming(&mut self.record, self.assembler.push(frame).ok()??)
    }

    fn incoming(
        record: &mut Option<RecordStream>,
        message: protocol::Message<'_>,
    ) -> Option<Incoming> {
        if message.event {
            return protocol::decode(message.bytes).map(Incoming::Event);
        }
        let id = message.id;
        if let Some(stream) = record.as_mut().filter(|s| s.id == id)
            && let Some(Response::Record {
                offset,
                total,
                data,
            }) = protocol::decode(message.bytes)
        {
            if usize::from(total) > protocol::RECORD_LIMIT
                || data.is_empty()
                || data.len() > MAX_CHUNK
                || usize::from(offset) != stream.data.len()
                || stream.data.len() + data.len() > usize::from(total)
                || *stream.total.get_or_insert(total) != total
            {
                *record = None;
                return Some(Incoming::Reply {
                    id,
                    bytes: Vec::new(),
                });
            }
            stream.data.extend_from_slice(data);
            let done = stream.data.len();
            if done < usize::from(total) {
                return Some(Incoming::Progress {
                    id,
                    done,
                    total: total.into(),
                });
            }
            let mut bytes = vec![0; done + 16];
            let n = protocol::encode(
                &Response::Record {
                    offset: 0,
                    total,
                    data: &stream.data,
                },
                &mut bytes,
            )?
            .len();
            bytes.truncate(n);
            *record = None;
            return Some(Incoming::Reply { id, bytes });
        }
        Some(Incoming::Reply {
            id: message.id,
            bytes: message.bytes.to_vec(),
        })
    }
}

pub trait Transport {
    fn bluetooth(&self) -> bool {
        false
    }
    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()>;
    /// Waits up to `timeout` for one input report.
    fn read(&mut self, timeout: Duration) -> io::Result<Option<[u8; REPORT]>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub protocol: u16,
    pub vendor: String,
    pub model: String,
    pub board: String,
    pub version: String,
    pub rows: u8,
    pub columns: u8,
    pub layers: u8,
    pub scalars: u16,
    pub tables: [u16; 6],
    pub layer_name_bytes: u8,
}

impl From<protocol::Description<'_>> for Device {
    fn from(d: protocol::Description<'_>) -> Self {
        Self {
            protocol: d.protocol,
            vendor: d.vendor.into(),
            model: d.model.into(),
            board: d.board.into(),
            version: d.version.into(),
            rows: d.rows,
            columns: d.columns,
            layers: d.layers,
            scalars: d.scalars,
            tables: d.tables,
            layer_name_bytes: d.layer_name_bytes,
        }
    }
}

impl Device {
    pub fn table_len(&self, table: Table) -> usize {
        usize::from(self.tables[table as usize])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scalar {
    pub name: String,
    pub min: u16,
    pub max: u16,
    pub value: u16,
}

/// Older devices still assign this slot a wire index. Skip it without shifting later writes.
pub fn retired_scalar(name: &str, min: u16, max: u16) -> bool {
    (name, min, max) == ("lighting.layer_fade_ms", 0, 2000)
}

pub const TABLES: [Table; 6] = [
    Table::Keys,
    Table::MultiActions,
    Table::Chords,
    Table::Macros,
    Table::Palette,
    Table::Colors,
];

pub struct Client<T> {
    transport: T,
    session: Session,
    pub events: Vec<Event>,
    pub timeout: Duration,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            session: Session::default(),
            events: Vec::new(),
            timeout: Duration::from_secs(2),
        }
    }

    fn call_for(&mut self, request: &Request<'_>, timeout: Duration) -> Result<Vec<u8>> {
        let mut buf = [0u8; MAX_MESSAGE];
        let message = protocol::encode(request, &mut buf).ok_or(Error::Malformed)?;
        self.call_raw(message, timeout)
    }

    /// Sends an encoded request and returns the encoded reply, for callers that keep their own
    /// request queue.
    pub fn call_raw(&mut self, message: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        self.call_with_progress(message, timeout, |_, _| {})
    }

    pub fn call_with_progress(
        &mut self,
        message: &[u8],
        timeout: Duration,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Vec<u8>> {
        let (id, frames) = self
            .session
            .transport_frames(self.transport.bluetooth(), message)?;
        for frame in &frames {
            self.transport.write(frame)?;
        }
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            let Some(frame) = self.transport.read(left)? else {
                continue;
            };
            match self
                .session
                .transport_accept(self.transport.bluetooth(), &frame)
            {
                Some(Incoming::Progress {
                    id: got,
                    done,
                    total,
                }) if got == id => progress(done, total),
                Some(Incoming::Event(event)) => self.events.push(event),
                Some(Incoming::Reply { id: got, bytes }) if got == id => return Ok(bytes),
                _ => {}
            }
        }
    }

    /// Sends a request and checks the reply, mapping rejections to errors.
    pub fn call<R>(
        &mut self,
        request: &Request<'_>,
        read: impl FnOnce(Response<'_>) -> Option<R>,
    ) -> Result<R> {
        let timeout = self.timeout;
        self.call_timeout(request, timeout, read)
    }

    fn call_timeout<R>(
        &mut self,
        request: &Request<'_>,
        timeout: Duration,
        read: impl FnOnce(Response<'_>) -> Option<R>,
    ) -> Result<R> {
        let bytes = self.call_for(request, timeout)?;
        match protocol::decode::<Response<'_>>(&bytes) {
            Some(Response::Rejected(reason)) => Err(Error::Rejected(reason)),
            Some(response) => read(response).ok_or(Error::Unexpected),
            None => Err(Error::Malformed),
        }
    }

    pub fn describe(&mut self) -> Result<Device> {
        self.call(&Request::Describe, |r| match r {
            Response::Description(d) => Some(Device::from(d)),
            _ => None,
        })
    }

    pub fn read_table(&mut self, table: Table, len: usize) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let chunk = (len - out.len()).min(MAX_CHUNK);
            let offset = out.len() as u16;
            let bytes = self.call(
                &Request::ReadTable {
                    table,
                    offset,
                    len: chunk as u16,
                },
                |r| match r {
                    Response::Table(data) => Some(data.to_vec()),
                    _ => None,
                },
            )?;
            if bytes.len() != chunk {
                return Err(Error::Unexpected);
            }
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }

    pub fn write_table(&mut self, table: Table, data: &[u8]) -> Result<()> {
        for (i, chunk) in data.chunks(MAX_CHUNK).enumerate() {
            self.call(
                &Request::WriteTable {
                    table,
                    offset: (i * MAX_CHUNK) as u16,
                    data: chunk,
                },
                |r| (r == Response::Done).then_some(()),
            )?;
        }
        Ok(())
    }

    pub fn scalars(&mut self, count: u16) -> Result<Vec<Scalar>> {
        (0..count)
            .map(|index| {
                let (name, min, max) = self.call(&Request::ScalarInfo { index }, |r| match r {
                    Response::ScalarInfo { name, min, max } => Some((name.to_owned(), min, max)),
                    _ => None,
                })?;
                let value = self.call(&Request::ReadScalar { index }, |r| match r {
                    Response::Scalar(v) => Some(v),
                    _ => None,
                })?;
                Ok(Scalar {
                    name,
                    min,
                    max,
                    value,
                })
            })
            .collect()
    }

    pub fn write_scalar(&mut self, index: u16, value: u16) -> Result<()> {
        self.call(&Request::WriteScalar { index, value }, |r| {
            (r == Response::Done).then_some(())
        })
    }

    pub fn layer_name(&mut self, layer: u8) -> Result<String> {
        self.call(&Request::ReadLayerName { layer }, |r| match r {
            Response::LayerName(name) => Some(name.to_owned()),
            _ => None,
        })
    }

    pub fn write_layer_name(&mut self, layer: u8, name: &str) -> Result<()> {
        self.call(&Request::WriteLayerName { layer, name }, |r| {
            (r == Response::Done).then_some(())
        })
    }

    pub fn mode(&mut self) -> Result<u8> {
        self.call(&Request::ReadMode, |r| match r {
            Response::Mode(m) => Some(m),
            _ => None,
        })
    }

    pub fn write_mode(&mut self, mode: u8) -> Result<()> {
        self.call(&Request::WriteMode { mode }, |r| {
            (r == Response::Done).then_some(())
        })
    }

    pub fn default_layer(&mut self) -> Result<u8> {
        self.call(&Request::ReadDefaultLayer, |r| match r {
            Response::DefaultLayer(layer) => Some(layer),
            _ => None,
        })
    }

    pub fn write_default_layer(&mut self, layer: u8) -> Result<()> {
        self.call(&Request::WriteDefaultLayer { layer }, |r| {
            (r == Response::Done).then_some(())
        })
    }

    pub fn keyscan(&mut self) -> Result<u8> {
        self.call(&Request::ReadKeyscan, |r| match r {
            Response::Keyscan(v) => Some(v),
            _ => None,
        })
    }

    pub fn write_keyscan(&mut self, interval: u8) -> Result<()> {
        self.call(&Request::WriteKeyscan { interval }, |r| {
            (r == Response::Done).then_some(())
        })
    }

    /// Saves to flash and waits for verification, which includes erasing three pages.
    pub fn save(&mut self) -> Result<SaveState> {
        self.call_timeout(&Request::Save, Duration::from_secs(10), |r| match r {
            Response::Save(state) => Some(state),
            _ => None,
        })
    }

    pub fn save_status(&mut self) -> Result<SaveState> {
        self.call(&Request::SaveStatus, |r| match r {
            Response::Save(state) => Some(state),
            _ => None,
        })
    }

    pub fn loader(&mut self, step: LoaderStep) -> Result<LoaderState> {
        self.call(&Request::Loader(step), |r| match r {
            Response::Loader(state) => Some(state),
            _ => None,
        })
    }

    /// Waits for pushed events without sending anything.
    pub fn listen(&mut self, timeout: Duration) -> Result<()> {
        if let Some(frame) = self.transport.read(timeout)?
            && let Some(Incoming::Event(event)) = self
                .session
                .transport_accept(self.transport.bluetooth(), &frame)
        {
            self.events.push(event);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
