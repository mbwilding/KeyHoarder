use super::{Keyboard, Output, ROWS, first_column};
use crate::roles::CAPACITY;

type Rows = [u16; ROWS];

#[derive(Default)]
pub(super) struct Burst {
    pub(super) paired: bool,
    target: Rows,
    edges: [u8; CAPACITY],
    count: usize,
    restored: Option<u8>,
}

impl Burst {
    pub(super) fn pending(&self) -> bool {
        self.count != 0 || self.restored.is_some()
    }

    fn finish_release(&mut self, visible: &mut Rows) {
        if let Some(pos) = self.restored.take() {
            visible[usize::from(pos / 16)] &= !(1 << (pos % 16));
        }
    }

    fn pop(&mut self) -> usize {
        let first = self.edges[0];
        self.edges.copy_within(1..self.count, 0);
        self.count -= 1;
        usize::from(first)
    }
}

impl Keyboard {
    pub fn begin_paired_scan(&mut self) {
        self.burst.paired = true;
    }

    pub(super) fn process_burst(
        &mut self,
        rows: Rows,
        combo: Option<u16>,
        service: &mut dyn FnMut(),
        emit: &mut dyn FnMut(Output),
    ) {
        let paired = core::mem::take(&mut self.burst.paired);
        let old = if self.burst.pending() {
            self.burst.target
        } else {
            self.previous
        };
        self.burst.target = rows;
        let mut visible = self.previous;
        self.burst.finish_release(&mut visible);
        for row in 0..ROWS {
            let mut changes = rows[row] ^ old[row];
            while changes != 0 {
                let col = first_column(changes);
                changes &= !(1 << col);
                self.burst.edges[self.burst.count] = (row * 16 + col) as u8;
                self.burst.count += 1;
                if self.burst.count == CAPACITY {
                    let pos = self.burst.pop();
                    visible[pos / 16] ^= 1 << (pos % 16);
                    self.process(visible, combo, &mut *service, &mut *emit);
                    service();
                }
            }
        }
        // Each completed slot supplies one reporting pass.
        for _ in 0..=usize::from(paired) {
            self.burst.finish_release(&mut visible);
            if self.burst.count != 0 {
                let pos = self.burst.pop();
                let row = pos / 16;
                let col = pos % 16;
                let mask = 1 << col;
                if visible[row] & mask != 0 && matches!(self.held[row][col], 0xe0..=0xe7) {
                    self.burst.restored = Some(pos as u8);
                } else {
                    visible[row] ^= mask;
                }
            }
            self.process(visible, combo, &mut *service, &mut *emit);
            if !self.burst.pending() {
                break;
            }
            service();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_matrix_reversal_drains_and_reconnect_discards_backlog() {
        let mut keyboard = Keyboard::default();
        let down = [u16::MAX; ROWS];
        let up = [0; ROWS];
        for rows in [down, up] {
            keyboard.begin_paired_scan();
            let mut polls = 0;
            keyboard.scan_rows(rows, || polls += 1, |_| {});
            assert!(polls >= 80 - CAPACITY);
            assert!(keyboard.burst.pending());
        }
        for _ in 0..CAPACITY {
            keyboard.scan_rows(up, || {}, |_| {});
        }
        assert!(!keyboard.burst.pending());
        assert_eq!(keyboard.previous, up);
        keyboard.begin_paired_scan();
        keyboard.scan_rows(down, || {}, |_| {});
        keyboard.reconnect(|_| {});
        keyboard.scan_rows(up, || {}, |_| {});
        assert!(!keyboard.burst.pending());
        assert_eq!(keyboard.previous, up);
    }
}
