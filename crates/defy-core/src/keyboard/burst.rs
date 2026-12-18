use super::{Keyboard, Output, ROWS, first_column};
use crate::roles::{CAPACITY, Edge, is_modifier};

type Rows = [u16; ROWS];

pub(super) enum Pass {
    Matrix,
    Queued(Option<usize>),
}

#[derive(Default)]
pub(super) struct Burst {
    pub(super) paired: bool,
    target: Rows,
    edges: [Edge; CAPACITY],
    count: usize,
    dual_keys: Rows,
    pub(super) resolved: Option<(u16, u32)>,
    pub(super) restored: u16,
}

impl Burst {
    pub(super) fn pending(&self) -> bool {
        self.count != 0 || self.restored != 0
    }
}

impl Keyboard {
    pub fn begin_paired_scan(&mut self) {
        self.burst.paired = true;
    }

    pub(super) fn needs_queue(&self, rows: &Rows) -> bool {
        if self.burst.paired || self.burst.pending() {
            return true;
        }
        if !self.uses_custom_map() {
            return false;
        }
        if self.lens.due(self.now)
            && rows
                .iter()
                .zip(self.previous)
                .map(|(now, old)| (now ^ old).count_ones())
                .sum::<u32>()
                >= CAPACITY as u32
        {
            return true;
        }
        for (row, &bits) in rows.iter().enumerate() {
            if self.burst.dual_keys[row] != 0 {
                return rows != &self.previous;
            }
            let mut pressed = bits & !self.previous[row];
            while pressed != 0 {
                let col = pressed.trailing_zeros() as usize;
                pressed &= pressed - 1;
                if self.roles.dual(self.map.lookup(row * 16 + col)) {
                    return true;
                }
            }
        }
        false
    }

    fn advance(
        &mut self,
        visible: &mut Rows,
        reporting: bool,
        combo: Option<u16>,
        service: &mut dyn FnMut(),
        emit: &mut dyn FnMut(Output),
    ) -> Option<usize> {
        let queue = &self.burst.edges[..self.burst.count];
        let edge = queue.first()?;
        let (code, extra) = if edge.down {
            let mapped = self.map.lookup(edge.position);
            let decision = self.roles.decide(queue, self.now, mapped, reporting)?;
            if self.roles.dual(mapped) {
                self.burst.dual_keys[edge.position / 16] |= 1 << (edge.position % 16);
            }
            decision
        } else {
            (0, None)
        };
        let mut position = self.flush(visible, reporting, code);
        if let Some(next) = extra {
            self.process(
                *visible,
                combo,
                Pass::Queued(None),
                &mut *service,
                &mut *emit,
            );
            service();
            position = self.flush(visible, reporting, next);
        }
        Some(position)
    }

    fn flush(&mut self, visible: &mut Rows, reporting: bool, code: u16) -> usize {
        let edge = self.burst.edges[0];
        let row = edge.position / 16;
        let col = edge.position % 16;
        let mask = 1 << col;
        if edge.down {
            self.burst.resolved = Some((code, edge.time));
            visible[row] |= mask;
        } else {
            if reporting {
                self.burst.restored = self.held[row][col];
            }
            self.burst.dual_keys[row] &= !mask;
            visible[row] &= !mask;
        }
        self.burst.edges.copy_within(1..self.burst.count, 0);
        self.burst.count -= 1;
        edge.position
    }

    /// Returns whether a macro was running before the reporting hook.
    pub(super) fn process_burst(
        &mut self,
        rows: Rows,
        combo: Option<u16>,
        service: &mut dyn FnMut(),
        emit: &mut dyn FnMut(Output),
    ) -> bool {
        let paired = core::mem::take(&mut self.burst.paired);
        let old = if self.burst.pending() {
            self.burst.target
        } else {
            self.previous
        };
        self.burst.target = rows;
        self.burst.restored = 0;
        let mut visible = self.previous;
        for row in 0..ROWS {
            let mut changes = rows[row] ^ old[row];
            while changes != 0 {
                let col = first_column(changes);
                let mask = 1 << col;
                changes &= !mask;
                let position = row * 16 + col;
                let down = rows[row] & mask != 0;
                let code = if down {
                    self.map.lookup(position)
                } else if self.previous[row] & mask != 0 {
                    self.held[row][col]
                } else {
                    0
                };
                if matches!(code, 54112..=54114) {
                    visible[row] = (visible[row] & !mask) | (rows[row] & mask);
                    continue;
                }
                if !down
                    && self.burst.count == 1
                    && self.burst.edges[0].position != position
                    && !is_modifier(self.held[row][col])
                {
                    visible[row] &= !mask;
                    self.burst.dual_keys[row] &= !mask;
                    continue;
                }
                self.burst.edges[self.burst.count] = Edge {
                    position,
                    down,
                    time: self.now,
                };
                self.burst.count += 1;
                if self.burst.count == CAPACITY {
                    assert!(
                        self.advance(&mut visible, false, combo, service, emit)
                            .is_some()
                    );
                    self.process(
                        visible,
                        combo,
                        Pass::Queued(None),
                        &mut *service,
                        &mut *emit,
                    );
                    service();
                }
            }
        }
        let playing = self.playback.active();
        // Each completed slot supplies one reporting pass.
        for _ in 0..=usize::from(paired) {
            self.burst.restored = 0;
            let position = self.advance(&mut visible, true, combo, service, emit);
            self.process(
                visible,
                combo,
                Pass::Queued(position),
                &mut *service,
                &mut *emit,
            );
            if position.is_none() || !self.burst.pending() {
                break;
            }
            service();
        }
        playing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::hid::Key;

    fn scan(k: &mut Keyboard, time: u32, bits: u16) {
        k.tick(time);
        k.scan_rows([bits, 0, 0, 0, 0], || {}, |_| {});
    }

    fn keyboard() -> Keyboard {
        let mut keyboard = Keyboard::default();
        let mut map = [0; 800];
        map[..5].copy_from_slice(&[
            0xc015,
            Key::B as u16,
            Key::C as u16,
            Key::D as u16,
            Key::E as u16,
        ]);
        keyboard.configure_keymap(&map, true);
        keyboard
    }

    #[test]
    fn a_release_behind_two_events_waits_for_its_turn() {
        let mut k = keyboard();
        scan(&mut k, 0, 4);
        scan(&mut k, 100, 5);
        scan(&mut k, 101, 7);
        scan(&mut k, 102, 3);
        assert_eq!(k.burst.count, 3);
        assert_eq!(k.keys[..2], [0, 1 << 6]);
        scan(&mut k, 351, 3);
        assert_eq!(k.keys[..2], [1, 1 << 6]);
        scan(&mut k, 352, 3);
        assert_eq!(k.keys[..2], [1, 0x60]);
        scan(&mut k, 353, 3);
        assert_eq!(k.keys[..2], [1, 0x60]);
        scan(&mut k, 354, 3);
        assert_eq!(k.keys[..2], [1, 1 << 5]);
        assert!(!k.burst.pending());
    }

    #[test]
    fn saturation_flushes_one_edge_at_insertion_then_one_at_reporting() {
        let mut k = keyboard();
        scan(&mut k, 0, 1);
        for pos in 1..=3 {
            scan(&mut k, 1, 1 | 1 << pos);
            scan(&mut k, 1, 1);
        }
        assert_eq!(k.burst.count, CAPACITY - 1);
        assert_eq!(k.keys, [0; 29]);
        scan(&mut k, 3, 17);
        assert_eq!(k.burst.count, CAPACITY - 2);
        assert_eq!(k.keys[..2], [0, 0x30]);
        for (turn, expected) in [0x30, 0x50, 0x50, 0x90, 0x90, 0x10].into_iter().enumerate() {
            scan(&mut k, 4 + turn as u32, 17);
            assert_eq!(k.keys[..2], [0, expected]);
        }
        assert_eq!(k.keys[2], 1);
        assert!(!k.burst.pending());
    }

    #[test]
    fn prior_interval_flush_keeps_the_old_address_for_the_second_decision() {
        let mut k = keyboard();
        k.map.custom.as_mut().unwrap()[1] = 0xc016;
        k.roles.configure([250, 0, 50, 75], [500, 144, 20, 236, 80]);
        for (time, bits) in [(0, 1), (1, 3), (2, 7), (3, 5), (4, 4)] {
            scan(&mut k, time, bits);
        }
        assert_eq!(k.keys[1], 1 << 4);
        assert_eq!(k.burst.count, 4);
        scan(&mut k, 5, 4);
        assert_eq!(k.burst.count, 2);
        assert_eq!(k.held[0][1..3], [Key::B as u16; 2]);
        for now in 6..=8 {
            scan(&mut k, now, 4);
        }
        assert_eq!(k.keys[1], 1 << 5);
        scan(&mut k, 9, 0);
        assert_eq!(k.keys, [0; 29]);
    }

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
