use core::cell::Cell;
use defy_core::hid::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, pipe::Pipe};

const FIFO_BYTES: usize = 8000;
const MAX_REPORT: usize = 64;
// Lengths above 64 and below the Lens flag encode a keyboard payload without its ID.
const KEYBOARD_TAG: u8 = MAX_REPORT as u8;
// Keep the ID slot, modifiers and first half of the NKRO bitmap.
const SHORT_KEYBOARD: usize = 2 + (KEYBOARD_REPORT_BYTES - 2) / 2;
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
        let needed = SCAN_BYTES + (1 + usize::from(paired)) * KEYBOARD_REPORT_BYTES;
        self.macro_lens.get() == 0 && self.fifo.free_capacity() >= needed
    }

    pub fn playback_space(&self) -> usize {
        PLAYBACK_WINDOW.saturating_sub(self.count.get())
    }

    pub fn try_keyboard(&self, mut data: [u8; KEYBOARD_REPORT_BYTES]) -> Result<(), ()> {
        self.write(Self::encode_keyboard(&mut data))
    }

    pub(super) fn encode_keyboard(data: &mut [u8; KEYBOARD_REPORT_BYTES]) -> &[u8] {
        let len = if data[SHORT_KEYBOARD..] == [0; KEYBOARD_REPORT_BYTES - SHORT_KEYBOARD] {
            SHORT_KEYBOARD
        } else {
            KEYBOARD_REPORT_BYTES
        };
        data[0] = KEYBOARD_TAG + (len - 1) as u8;
        &data[..len]
    }

    #[cfg(feature = "hid-tracking")]
    pub(super) fn append_keyboards(&self, bytes: &[u8], count: usize) {
        if count != 0 {
            self.write(bytes).unwrap();
            self.count.set(self.count.get() + count - 1);
        }
    }

    pub fn try_send(&self, report: Report) -> Result<(), ()> {
        self.write(&report.0[..=report.len()])?;
        if report.is_lens() {
            self.macro_lens.set(self.macro_lens.get() + 1);
        }
        Ok(())
    }

    fn write(&self, mut bytes: &[u8]) -> Result<(), ()> {
        if self.fifo.free_capacity() < bytes.len() {
            return Err(());
        }
        while !bytes.is_empty() {
            bytes = &bytes[self.fifo.try_write(bytes).unwrap()..];
        }
        self.count.set(self.count.get() + 1);
        Ok(())
    }

    #[cfg(feature = "rearm-recovery")]
    pub fn take_queued(&self) -> Option<Report> {
        if self.fifo.is_empty() {
            return None;
        }
        let core::task::Poll::Ready(report) = embassy_futures::poll_once(self.receive()) else {
            unreachable!()
        };
        Some(report)
    }

    pub async fn receive(&self) -> Report {
        let mut report = Report([0; MAX_REPORT + 1]);
        self.fifo.read(&mut report.0[..1]).await;
        // No yield within a record, even when the pipe wraps.
        let tag = report.0[0];
        let mut payload = if tag > KEYBOARD_TAG && tag < LENS {
            report.0[0] = KEYBOARD_REPORT_BYTES as u8;
            report.0[1] = KEYBOARD_REPORT_ID;
            &mut report.0[2..2 + usize::from(tag - KEYBOARD_TAG)]
        } else {
            let len = report.len();
            &mut report.0[1..=len]
        };
        while !payload.is_empty() {
            let read = self.fifo.try_read(payload).unwrap();
            payload = &mut payload[read..];
        }
        if report.is_lens() {
            self.macro_lens.set(self.macro_lens.get() - 1);
        }
        self.count.set(self.count.get() - 1);
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embassy_futures::poll_once;

    fn next(queue: &Reports) -> Report {
        let core::task::Poll::Ready(report) = poll_once(queue.receive()) else {
            panic!("missing report")
        };
        report
    }

    #[test]
    fn keyboard_restores_modifiers_and_every_bitmap_byte() {
        let queue = Reports::new();
        for index in 1..KEYBOARD_REPORT_BYTES {
            let mut bytes = [0; KEYBOARD_REPORT_BYTES];
            bytes[0] = KEYBOARD_REPORT_ID;
            bytes[index] = 0xff;
            queue.try_keyboard(bytes).unwrap();
            assert_eq!(queue.fifo.len(), if index < 16 { 16 } else { 30 });
            assert_eq!(next(&queue).bytes(), bytes);
        }
    }

    #[test]
    fn keyboard_records_wrap_without_splitting_or_reordering_mixed_reports() {
        let mut low = [0; KEYBOARD_REPORT_BYTES];
        low[0] = KEYBOARD_REPORT_ID;
        let mut high = low;
        high[KEYBOARD_REPORT_BYTES - 1] = 0x20;
        for (first, second) in [(low, high), (high, low)] {
            let queue = Reports::new();
            let count = FIFO_BYTES / (MAX_REPORT + 1);
            let raw = [5; MAX_REPORT];
            for _ in 0..count {
                queue.try_send(Report::new(&raw)).unwrap();
            }
            assert!(queue.try_keyboard(first).is_err());
            for _ in 0..2 {
                assert_eq!(next(&queue).bytes(), raw);
            }
            queue.try_keyboard(first).unwrap();
            queue.try_send(Report::lens(raw)).unwrap();
            queue.try_keyboard(second).unwrap();
            queue.try_send(Report::new(&[4, 0])).unwrap();
            for _ in 2..count {
                let report = next(&queue);
                assert!(!report.is_lens());
                assert_eq!(report.bytes(), raw);
            }
            assert_eq!(next(&queue).bytes(), first);
            assert!(!queue.can_yield_to_lens(true));
            let lens = next(&queue);
            assert!(lens.is_lens());
            assert_eq!(lens.bytes(), raw);
            assert!(queue.can_yield_to_lens(true));
            assert_eq!(next(&queue).bytes(), second);
            assert_eq!(next(&queue).bytes(), [4, 0]);
            assert_eq!(queue.playback_space(), PLAYBACK_WINDOW);
            assert!(poll_once(queue.receive()).is_pending());
        }
    }
}
