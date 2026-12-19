#![allow(dead_code)]

use config_protocol::{
    self as protocol, Event, MAX_CHUNK, MAX_MESSAGE, PAYLOAD, REPORT, Request, Response, Table,
};
use core::cell::{Cell, UnsafeCell};
use dygma_neuron_wireless::vbus::SessionPower;

pub struct Power;
impl SessionPower for Power {
    fn begin_session(&self) -> bool {
        true
    }
    fn take_removal(&self) -> bool {
        false
    }
}

/// Byte length of the colour map, read back as the configuration load.
pub const COLORS: usize = 1780;
/// Polls a host waits after a response before it sends the next request.
const GAP: usize = 2;
const POOL: usize = 8 * 1024;
const STEPS: usize = 8;

struct Pool {
    bytes: UnsafeCell<[u8; POOL]>,
    used: Cell<usize>,
}

// The guests run on one core without preemption of this code.
unsafe impl Sync for Pool {}

static FRAMES: Pool = Pool {
    bytes: UnsafeCell::new([0; POOL]),
    used: Cell::new(0),
};

fn alloc(len: usize) -> &'static mut [u8] {
    let start = FRAMES.used.get();
    assert!(start + len <= POOL);
    FRAMES.used.set(start + len);
    // Each range is handed out once.
    unsafe { core::slice::from_raw_parts_mut(FRAMES.bytes.get().cast::<u8>().add(start), len) }
}

#[derive(Clone, Copy)]
struct Step {
    frames: &'static [u8],
    replies: usize,
}

/// Configuration requests as OUT frames, with the response frames each one expects.
#[derive(Clone, Copy)]
pub struct Script {
    steps: [Step; STEPS],
    len: usize,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            steps: [Step {
                frames: &[],
                replies: 0,
            }; STEPS],
            len: 0,
        }
    }
}

fn response_frames(request: &Request<'_>) -> usize {
    static ZERO: [u8; MAX_CHUNK] = [0; MAX_CHUNK];
    let mut out = [0; MAX_MESSAGE];
    let response = match *request {
        Request::ReadTable { len, .. } => Response::Table(&ZERO[..usize::from(len)]),
        _ => Response::Done,
    };
    protocol::encode(&response, &mut out)
        .unwrap()
        .len()
        .div_ceil(PAYLOAD)
}

impl Script {
    #[inline(never)]
    pub fn push(mut self, request: Request<'_>) -> Self {
        let mut message = [0; MAX_MESSAGE];
        let bytes = protocol::encode(&request, &mut message).unwrap();
        let count = bytes.len().div_ceil(PAYLOAD).max(1);
        let frames = alloc(count * REPORT);
        let id = self.len as u16 + 1;
        for (out, frame) in frames
            .as_chunks_mut::<REPORT>()
            .0
            .iter_mut()
            .zip(protocol::frames(id, false, bytes))
        {
            *out = frame;
        }
        self.steps[self.len] = Step {
            frames,
            replies: response_frames(&request),
        };
        self.len += 1;
        self
    }

    #[inline(never)]
    pub fn read(mut self, table: Table, len: usize) -> Self {
        for offset in (0..len).step_by(MAX_CHUNK) {
            self = self.push(Request::ReadTable {
                table,
                offset: offset as u16,
                len: (len - offset).min(MAX_CHUNK) as u16,
            });
        }
        self
    }

    #[inline(never)]
    pub fn write(mut self, table: Table, data: &[u8]) -> Self {
        for (i, chunk) in data.chunks(MAX_CHUNK).enumerate() {
            self = self.push(Request::WriteTable {
                table,
                offset: (i * MAX_CHUNK) as u16,
                data: chunk,
            });
        }
        self
    }

    /// Writes 16 bit words, little endian.
    #[inline(never)]
    pub fn words(self, table: Table, words: &[u16]) -> Self {
        let mut bytes = [0; 1600];
        let bytes = &mut bytes[..words.len() * 2];
        for (pair, word) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(words) {
            *pair = word.to_le_bytes();
        }
        self.write(table, bytes)
    }

    /// Writes a full custom keymap: `first` followed by `rest` up to 800 keys.
    #[inline(never)]
    pub fn keymap(self, first: &[u16], rest: u16) -> Self {
        let mut keys = [rest; 800];
        keys[..first.len()].copy_from_slice(first);
        self.words(Table::Keys, &keys)
    }

    pub fn only_custom(self) -> Self {
        self.push(Request::WriteLayout {
            only_custom: true,
            default_layer: 0,
        })
    }

    /// Reads the whole colour map, built once per guest.
    pub fn colors() -> Self {
        if let Some(script) = HOST.colors.get() {
            return script;
        }
        let script = Self::default().read(Table::Colors, COLORS);
        HOST.colors.set(Some(script));
        script
    }

    pub fn requests(&self) -> usize {
        self.len
    }

    /// Response frames for the whole script.
    pub fn replies(&self) -> usize {
        self.steps[..self.len].iter().map(|s| s.replies).sum()
    }

    /// Response bytes for the whole script.
    pub fn output(&self) -> usize {
        self.replies() * REPORT
    }
}

struct Host {
    script: Cell<Script>,
    next: Cell<usize>,
    /// Reply counts at the first and after the last frame of the outstanding response.
    outstanding: Cell<Option<(usize, usize)>>,
    since: Cell<usize>,
    streaming: Cell<bool>,
    events: Cell<usize>,
    last: Cell<Option<Event>>,
    colors: Cell<Option<Script>>,
}

unsafe impl Sync for Host {}

static HOST: Host = Host {
    script: Cell::new(Script {
        steps: [Step {
            frames: &[],
            replies: 0,
        }; STEPS],
        len: 0,
    }),
    next: Cell::new(0),
    outstanding: Cell::new(None),
    since: Cell::new(GAP),
    streaming: Cell::new(false),
    events: Cell::new(0),
    last: Cell::new(None),
    colors: Cell::new(None),
};

/// Starts a script. The host sends each request once the previous response has arrived and
/// the device has had `GAP` polls to deliver pushed events.
pub fn load(script: Script) {
    assert_eq!(HOST.next.get(), HOST.script.get().len);
    HOST.script.set(script);
    HOST.next.set(0);
}

/// Runs the host side before a USB poll: collects a pushed event and sends the next request.
pub fn pump(input: &Cell<&'static [u8]>, replies: &Cell<usize>, event: &Cell<Option<[u8; 64]>>) {
    if let Some(event) = take_event(event) {
        HOST.events.set(HOST.events.get() + 1);
        HOST.last.set(Some(event));
    }
    let count = replies.get();
    if let Some((start, end)) = HOST.outstanding.get() {
        assert!(count <= end);
        if count < end {
            HOST.streaming.set(count > start);
            return;
        }
        HOST.outstanding.set(None);
        HOST.since.set(0);
    }
    HOST.streaming.set(false);
    let script = HOST.script.get();
    let next = HOST.next.get();
    if next < script.len && input.get().is_empty() && HOST.since.get() >= GAP {
        let step = script.steps[next];
        input.set(step.frames);
        HOST.next.set(next + 1);
        HOST.outstanding.set(Some((count, count + step.replies)));
        return;
    }
    HOST.since.set(HOST.since.get() + 1);
}

/// Checks the configuration IN bytes from one poll: one frame while a response is part way
/// through, otherwise one frame or none.
pub fn check(sent: usize) {
    if HOST.streaming.get() {
        assert_eq!(sent, REPORT);
    } else {
        assert!(sent == 0 || sent == REPORT);
    }
}

/// True once every request in the script has its full response.
pub fn finished(replies: usize) -> bool {
    HOST.next.get() == HOST.script.get().len
        && HOST.outstanding.get().is_none_or(|(_, end)| replies >= end)
}

/// Pushed events the host collected without a test looking at them, and the last one.
pub fn events() -> (usize, Option<Event>) {
    (HOST.events.get(), HOST.last.get())
}

pub fn decode(frame: &[u8; 64]) -> Event {
    assert_eq!(frame[0] & protocol::EVENT, protocol::EVENT);
    let len = usize::from(frame[4]);
    protocol::decode(&frame[protocol::HEADER..protocol::HEADER + len]).unwrap()
}

pub fn take_event(event: &Cell<Option<[u8; 64]>>) -> Option<Event> {
    event.take().as_ref().map(decode)
}
