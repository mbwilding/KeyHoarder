#![no_std]
#![forbid(unsafe_code)]

//! Configuration over a vendor HID interface. Each 64 byte report is one frame: flags, request
//! ID, sequence and length, then up to 59 payload bytes. A message is a postcard encoding of a
//! [`Request`], [`Response`] or [`Event`] split across frames.

use serde::{Deserialize, Serialize};

pub const REPORT: usize = 64;
pub const HEADER: usize = 5;
pub const PAYLOAD: usize = REPORT - HEADER;
/// The largest individual wire message.
pub const MAX_MESSAGE: usize = 512;
/// The largest table slice a single request may read or write.
pub const MAX_CHUNK: usize = 448;
pub const RECORD_LIMIT: usize = 8192;
pub const VERSION: u16 = 1;
/// HID usage page and usage of the configuration collection.
pub const USAGE_PAGE: u16 = 0xff60;
pub const USAGE: u16 = 0x61;

pub const FIRST: u8 = 1;
pub const LAST: u8 = 2;
pub const EVENT: u8 = 4;

/// Report descriptor for the configuration interface: 64 byte input and output reports without
/// report IDs on the vendor usage page.
pub const REPORT_DESCRIPTOR: &[u8] = &[
    0x06, 0x60, 0xff, // Usage Page (0xFF60)
    0x09, 0x61, // Usage (0x61)
    0xa1, 0x01, // Collection (Application)
    0x09, 0x62, //   Usage (0x62)
    0x15, 0x00, //   Logical Minimum (0)
    0x26, 0xff, 0x00, //   Logical Maximum (255)
    0x95, 0x40, //   Report Count (64)
    0x75, 0x08, //   Report Size (8)
    0x81, 0x02, //   Input (Data, Variable, Absolute)
    0x09, 0x63, //   Usage (0x63)
    0x15, 0x00, //   Logical Minimum (0)
    0x26, 0xff, 0x00, //   Logical Maximum (255)
    0x95, 0x40, //   Report Count (64)
    0x91, 0x02, //   Output (Data, Variable, Absolute)
    0xc0, // End Collection
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Header,
    Sequence,
    Overflow,
}

/// Splits `message` into frames for request `id`.
pub fn frames(id: u16, event: bool, message: &[u8]) -> impl Iterator<Item = [u8; REPORT]> + '_ {
    let count = message.len().div_ceil(PAYLOAD).max(1);
    (0..count).map(move |i| {
        let chunk = message
            .get(i * PAYLOAD..((i + 1) * PAYLOAD).min(message.len()))
            .unwrap_or(&[]);
        let mut frame = [0; REPORT];
        frame[0] = (u8::from(i == 0) * FIRST)
            | (u8::from(i + 1 == count) * LAST)
            | (u8::from(event) * EVENT);
        frame[1..3].copy_from_slice(&id.to_le_bytes());
        frame[3] = i as u8;
        frame[4] = chunk.len() as u8;
        frame[HEADER..HEADER + chunk.len()].copy_from_slice(chunk);
        frame
    })
}

/// Reassembles one message at a time from frames.
pub struct Assembler<const N: usize> {
    buf: [u8; N],
    len: usize,
    id: u16,
    next: u8,
    active: bool,
}

impl<const N: usize> Default for Assembler<N> {
    fn default() -> Self {
        Self {
            buf: [0; N],
            len: 0,
            id: 0,
            next: 0,
            active: false,
        }
    }
}

pub struct Message<'a> {
    pub id: u16,
    pub event: bool,
    pub bytes: &'a [u8],
}

impl<const N: usize> Assembler<N> {
    /// Adds a frame. Returns the message when its last frame arrives. An error drops the
    /// partial message so the next first frame starts cleanly.
    pub fn push(&mut self, frame: &[u8]) -> Result<Option<Message<'_>>, FrameError> {
        let [flags, lo, hi, seq, len, ..] = *frame else {
            return Err(FrameError::Header);
        };
        let id = u16::from_le_bytes([lo, hi]);
        let len = usize::from(len);
        if frame.len() < HEADER + len || len > PAYLOAD {
            self.active = false;
            return Err(FrameError::Header);
        }
        if flags & FIRST != 0 {
            self.active = true;
            self.len = 0;
            self.id = id;
            self.next = 0;
        }
        if !self.active || id != self.id || seq != self.next {
            self.active = false;
            return Err(FrameError::Sequence);
        }
        let Some(slot) = self.buf.get_mut(self.len..self.len + len) else {
            self.active = false;
            return Err(FrameError::Overflow);
        };
        slot.copy_from_slice(&frame[HEADER..HEADER + len]);
        self.len += len;
        self.next = self.next.wrapping_add(1);
        if flags & LAST == 0 {
            return Ok(None);
        }
        self.active = false;
        Ok(Some(Message {
            id,
            event: flags & EVENT != 0,
            bytes: &self.buf[..self.len],
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Table {
    /// User-facing key codes, little endian, layer after layer of rows and columns.
    Keys,
    MultiActions,
    Chords,
    Macros,
    Palette,
    Colors,
}

impl Table {
    /// Alignment of table offsets and lengths in bytes.
    pub const fn unit(self) -> usize {
        match self {
            Self::Palette => 4,
            Self::Macros => 1,
            Self::Keys | Self::MultiActions | Self::Chords | Self::Colors => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoaderStep {
    Status,
    Arm,
    Confirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Maintenance {
    RestartController,
    RestartHalves,
    RightRecovery(LoaderStep),
    LeftRecovery(LoaderStep),
    // Reserve wire tags 4 to 8 so UpdateHalves stays at tag 9.
    Removed4,
    Removed5,
    Removed6,
    Removed7,
    Removed8,
    UpdateHalves(LoaderStep),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request<'a> {
    Describe,
    ReadTable {
        table: Table,
        offset: u16,
        len: u16,
    },
    WriteTable {
        table: Table,
        offset: u16,
        data: &'a [u8],
    },
    ScalarInfo {
        index: u16,
    },
    ReadScalar {
        index: u16,
    },
    WriteScalar {
        index: u16,
        value: u16,
    },
    ReadLayerName {
        layer: u8,
    },
    WriteLayerName {
        layer: u8,
        name: &'a str,
    },
    ReadMode,
    WriteMode {
        mode: u8,
    },
    Layers,
    MoveToLayer {
        layer: u8,
    },
    Save,
    SaveStatus,
    Loader(LoaderStep),
    ReadDefaultLayer,
    WriteDefaultLayer {
        layer: u8,
    },
    ReadKeyscan,
    WriteKeyscan {
        interval: u8,
    },
    ActivateLayer {
        layer: u8,
    },
    DeactivateLayer {
        layer: u8,
    },
    SetLayers {
        mask: u32,
    },
    StepMode {
        next: bool,
    },
    TriggerMacro {
        id: u8,
    },
    Telemetry,
    /// Asks a wireless side for a fresh battery status.
    RefreshBattery {
        right: bool,
    },
    /// Engine state as little endian words.
    State(EngineState),
    Diagnostics(Diagnostic),
    /// Starts or stops [`Event::Keys`]. Off at the start of every session.
    WatchKeys {
        on: bool,
    },
    /// Subscribe to changes after the initial telemetry snapshot.
    WatchBattery {
        on: bool,
    },
    Maintenance(Maintenance),
    Snapshot,
    ReadRecord,
    /// Subscribe to changes in battery readings and active links.
    WatchTelemetry {
        on: bool,
    },
    ReadScreenStatus,
    WriteScreen {
        right: bool,
        data: &'a [u8],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineState {
    Chords,
    AutoShift,
    CapsWord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Diagnostic {
    /// SPI link counters as little endian words, in the `diagnostic_wire` order.
    Spi,
    SettingsPages,
    HalfLoaders,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    pub connected: bool,
    pub device: u16,
    pub level: Option<u8>,
    pub status: Option<u8>,
    pub version: Option<u32>,
}

pub use keyboard_links::Link;

impl Side {
    /// Preserve the original side numbers for hosts using the battery only subscription.
    pub fn telemetry(t: keyboard_links::Telemetry) -> [Self; 2] {
        let side = |info: keyboard_links::Info, right: u16| {
            let first = match info.link {
                Link::Cable => 1,
                Link::Radio => 3,
                Link::Bluetooth => 9,
            };
            Self {
                connected: info.connected,
                device: if info.connected { first + right } else { 0 },
                level: info.level,
                status: info.status,
                version: info.version,
            }
        };
        [side(t.left, 0), side(t.right, 1)]
    }

    pub fn link(&self) -> Option<Link> {
        if !self.connected {
            return None;
        }
        match self.device {
            1 | 2 => Some(Link::Cable),
            3 | 4 => Some(Link::Radio),
            9 | 10 => Some(Link::Bluetooth),
            _ => None,
        }
    }

    /// Full at 1% on cable is reserved for a disconnected battery switch.
    pub fn battery_switch_off(&self) -> bool {
        self.connected
            && matches!(self.device, 1 | 2)
            && self.status == Some(2)
            && self.level == Some(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pages {
    Unknown,
    ReadFailed,
    Scanned { loader: u32, blank: [bool; 2] },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    Malformed,
    Unsupported,
    OutOfRange,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveState {
    Disabled,
    Ready,
    Pending,
    Saved,
    Loaded,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoaderState {
    Unavailable,
    KeyRequired,
    Waiting,
    Confirmed,
    Entering,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description<'a> {
    pub protocol: u16,
    /// Directory names under `keyboards/`, so clients can find the keyboard manifest.
    pub vendor: &'a str,
    pub model: &'a str,
    /// The firmware binary running on this controller.
    pub board: &'a str,
    /// Firmware version, independent of the protocol version.
    pub version: &'a str,
    pub rows: u8,
    pub columns: u8,
    pub layers: u8,
    pub scalars: u16,
    /// Byte lengths of [`Table::Keys`] through [`Table::Colors`], in order.
    pub tables: [u16; 6],
    pub layer_name_bytes: u8,
    pub chip_id: Option<[u32; 2]>,
    pub chip_info: Option<[u32; 5]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response<'a> {
    Done,
    Rejected(Reason),
    Description(Description<'a>),
    Table(&'a [u8]),
    ScalarInfo {
        name: &'a str,
        min: u16,
        max: u16,
    },
    Scalar(u16),
    LayerName(&'a str),
    Mode(u8),
    Layers {
        active: u32,
        top: u8,
    },
    Save(SaveState),
    Loader(LoaderState),
    DefaultLayer(u8),
    Keyscan(u8),
    Telemetry([Side; 2]),
    Pages(Pages),
    Snapshot {
        checksum: u32,
        len: u16,
        fields: &'a [u8],
        top: u8,
        save: SaveState,
    },
    Record {
        offset: u16,
        total: u16,
        data: &'a [u8],
    },
    ScreenStatus(ScreenStatus),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenStatus {
    pub bluetooth: Option<(u8, Option<i8>)>,
    pub locks: u8,
    pub signal: Option<u8>,
    pub synchronised: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub connected: bool,
    pub level: Option<u8>,
    pub status: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Layer(u8),
    /// Retired event 1. Keep the wire numbers of subsequent events stable.
    #[doc(hidden)]
    Reserved([u8; 2]),
    Save(SaveState),
    /// Held keys as little endian u16 rows. Bit zero is column zero, even on narrow boards.
    /// Sent on each change while watching. Only the latest state is kept.
    Keys([u8; KEY_BYTES]),
    /// Latest left and right readings, only while subscribed.
    Battery([Battery; 2]),
    Telemetry([Side; 2]),
    /// Last measured millivolts per side. Zero means unavailable.
    #[cfg(any(not(target_os = "none"), feature = "voltage"))]
    Voltage([u16; 2]),
    #[cfg(all(target_os = "none", not(feature = "voltage")))]
    #[doc(hidden)]
    ReservedVoltage,
    /// Toggle the desktop overlay on a tap. A hold temporarily shows it.
    Overlay {
        toggle: bool,
        held: bool,
    },
}

/// Bytes of the [`Event::Keys`] bitmap.
pub const KEY_BYTES: usize = 16;

/// Byte and mask in the live HID bitmap for a row-major keymap position.
pub fn key_bit(rows: u8, columns: u8, position: usize) -> Option<(usize, u8)> {
    let columns = usize::from(columns);
    if !(1..=u16::BITS as usize).contains(&columns) {
        return None;
    }
    let row = position / columns;
    if row >= usize::from(rows) || row >= KEY_BYTES / 2 {
        return None;
    }
    let column = position % columns;
    Some((row * 2 + column / 8, 1 << (column % 8)))
}

pub fn encode<'b, T: Serialize>(value: &T, out: &'b mut [u8]) -> Option<&'b mut [u8]> {
    postcard::to_slice(value, out).ok()
}

pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Option<T> {
    postcard::from_bytes(bytes).ok()
}

#[cfg(test)]
mod tests;

#[cfg(any(not(target_os = "none"), feature = "ble-config"))]
mod bluetooth;
#[cfg(any(not(target_os = "none"), feature = "ble-config"))]
pub use bluetooth::{BLE_DESCRIPTOR, BLE_ID, BLE_REPORT, bluetooth_frames};
