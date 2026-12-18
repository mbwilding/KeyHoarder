use core::cell::Cell;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, pipe::Pipe};

const FIFO_BYTES: usize = 8000;
const MAX_REPORT: usize = 64;
const KEYBOARD_REPORT: usize = 30;
const SCAN_BYTES: usize = super::SCAN_RESERVE * (MAX_REPORT + 1);
const LENS: u8 = 0x80;
const PLAYBACK_WINDOW: usize = 16;

pub(super) struct Report([u8; MAX_REPORT + 1]);

impl Report {
    pub fn new(bytes: &[u8]) -> Self {
        let mut record = Self([0; MAX_REPORT + 1]);
        record.0[1..=bytes.len()].copy_from_slice(bytes);
        record.0[0] = bytes.len() as u8;
        record
    }

    pub fn lens(data: [u8; MAX_REPORT]) -> Self {
        let mut record = Self::new(&data);
        record.0[0] |= LENS;
        record
    }

    pub fn is_lens(&self) -> bool {
        self.0[0] & LENS != 0
    }

    fn len(&self) -> usize {
        (self.0[0] & !LENS) as usize
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0[1..=self.len()]
    }
}

pub(super) struct Reports {
    fifo: Pipe<NoopRawMutex, FIFO_BYTES>,
    count: Cell<usize>,
    macro_lens: Cell<usize>,
}

impl Reports {
    pub fn new() -> Self {
        Self {
            fifo: Pipe::new(),
            count: Cell::new(0),
            macro_lens: Cell::new(0),
        }
    }

    pub fn clear(&self) {
        self.fifo.clear();
        self.count.set(0);
        self.macro_lens.set(0);
    }

    pub fn scan_space(&self) -> bool {
        self.fifo.free_capacity() >= SCAN_BYTES
    }

    pub fn can_yield_to_lens(&self, paired: bool) -> bool {
        // Allow one incoming key per Lens write, including a paired release.
        let needed = SCAN_BYTES + (1 + usize::from(paired)) * (KEYBOARD_REPORT + 1);
        self.macro_lens.get() == 0 && self.fifo.free_capacity() >= needed
    }

    pub fn playback_space(&self) -> usize {
        PLAYBACK_WINDOW.saturating_sub(self.count.get())
    }

    pub fn try_send(&self, report: Report) -> Result<(), ()> {
        let mut bytes = &report.0[..=report.len()];
        if self.fifo.free_capacity() < bytes.len() {
            return Err(());
        }
        while !bytes.is_empty() {
            bytes = &bytes[self.fifo.try_write(bytes).unwrap()..];
        }
        if report.is_lens() {
            self.macro_lens.set(self.macro_lens.get() + 1);
        }
        self.count.set(self.count.get() + 1);
        Ok(())
    }

    pub async fn receive(&self) -> Report {
        let mut report = Report([0; MAX_REPORT + 1]);
        self.fifo.read(&mut report.0[..1]).await;
        // No yield within a record, even when the pipe wraps.
        let len = report.len();
        let mut read = 1;
        while read <= len {
            read += self.fifo.try_read(&mut report.0[read..=len]).unwrap();
        }
        if report.is_lens() {
            self.macro_lens.set(self.macro_lens.get() - 1);
        }
        self.count.set(self.count.get() - 1);
        report
    }
}
