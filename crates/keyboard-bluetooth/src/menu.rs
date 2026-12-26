use crate::bonds::COUNT;

pub trait Mapping: Default {
    const REJOIN_MS: u32;
    const COLUMNS: u16;
    const EXIT: u16;
    fn slot(column: u8) -> Option<u8>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Pair(u8),
    Reconnect(u8),
    Forget(u8),
    Exit,
}

pub const CLEAR_HOLD_MS: u32 = 1000;

#[derive(Default)]
pub struct Menu<M, const ROWS: usize> {
    mapping: core::marker::PhantomData<M>,
    gesture: Gesture,
    interrupted: Option<u32>,
}

#[derive(Default)]
enum Gesture {
    #[default]
    WaitForRelease,
    Ready,
    Selecting(u8),
    Clearing {
        column: u8,
        since: u32,
    },
}

impl<M: Mapping, const ROWS: usize> Menu<M, ROWS> {
    fn slot(column: u8) -> Option<u8> {
        M::slot(column).filter(|&id| usize::from(id) < COUNT)
    }

    pub fn selecting(&self) -> bool {
        matches!(self.gesture, Gesture::Selecting(_))
    }

    pub fn after_release() -> Self {
        Self {
            gesture: Gesture::Ready,
            ..Self::default()
        }
    }

    pub fn docked(
        &mut self,
        rows: [u16; ROWS],
        columns: u16,
        previous_columns: u16,
        toggle: bool,
        occupied: [bool; COUNT],
        now_ms: u32,
    ) -> Option<Choice> {
        const {
            assert!(ROWS >= 2, "slot selection and clearing need two rows");
        }
        let previous = core::mem::take(&mut self.gesture);
        if columns != 0 && rows == [0; ROWS] {
            self.gesture = Gesture::Ready;
            return None;
        }
        if toggle && matches!(previous, Gesture::Ready) {
            return Some(Choice::Exit);
        }
        if rows[2..].iter().any(|&row| row != 0) {
            return None;
        }
        let (top, below) = (rows[0], rows[1]);
        if top == 0 && below & columns & previous_columns != 0 {
            return self.clearing(below, previous, occupied, now_ms);
        }
        if below != 0 {
            return None;
        }
        if !matches!(previous, Gesture::Ready)
            || !top.is_power_of_two()
            || top & columns & previous_columns == 0
        {
            return None;
        }
        let column = top.trailing_zeros() as u8;
        if M::EXIT & (1 << column) != 0 {
            return Some(Choice::Exit);
        }
        let id = Self::slot(column)?;
        Some(Self::chosen(id, occupied))
    }

    fn chosen(id: u8, occupied: [bool; COUNT]) -> Choice {
        if occupied[usize::from(id)] {
            Choice::Reconnect(id)
        } else {
            Choice::Pair(id)
        }
    }

    #[inline(never)]
    fn clearing(
        &mut self,
        row: u16,
        previous: Gesture,
        occupied: [bool; COUNT],
        now_ms: u32,
    ) -> Option<Choice> {
        let column = row.trailing_zeros() as u8;
        let id = Self::slot(column)?;
        if !row.is_power_of_two() || !occupied[usize::from(id)] {
            return None;
        }
        let since = match previous {
            Gesture::Ready => now_ms,
            Gesture::Clearing {
                column: held,
                since,
            } if held == column => since,
            _ => return None,
        };
        if now_ms.wrapping_sub(since) >= CLEAR_HOLD_MS {
            return Some(Choice::Forget(id));
        }
        self.gesture = Gesture::Clearing { column, since };
        None
    }

    pub fn sample(
        &mut self,
        rows: [u16; ROWS],
        reported_columns: u16,
        occupied: [bool; COUNT],
        now_ms: u32,
    ) -> Option<Choice> {
        const {
            assert!(ROWS >= 2, "slot selection and clearing need two rows");
        }
        if self
            .interrupted
            .is_some_and(|start| now_ms.wrapping_sub(start) >= M::REJOIN_MS)
        {
            self.gesture = Gesture::WaitForRelease;
        }
        if reported_columns != M::COLUMNS {
            if self.selecting() {
                self.interrupted.get_or_insert(now_ms);
            } else {
                self.gesture = Gesture::WaitForRelease;
            }
            return None;
        }
        self.interrupted = None;
        let previous = core::mem::take(&mut self.gesture);
        if rows == [0; ROWS] {
            self.gesture = Gesture::Ready;
            if let Gesture::Selecting(column) = previous {
                let id = Self::slot(column)?;
                return Some(Self::chosen(id, occupied));
            }
            return None;
        }
        if rows.iter().map(|row| row.count_ones()).sum::<u32>() != 1 {
            return None;
        }
        let column = (rows[0] | rows[1]).trailing_zeros() as u8;
        if rows[0] != 0 {
            if M::EXIT & (1 << column) != 0 && matches!(previous, Gesture::Ready) {
                return Some(Choice::Exit);
            }
            if Self::slot(column).is_some()
                && (matches!(previous, Gesture::Ready)
                    || matches!(previous, Gesture::Selecting(held) if held == column))
            {
                self.gesture = Gesture::Selecting(column);
            }
        } else if rows[1] != 0 {
            return self.clearing(rows[1], previous, occupied, now_ms);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Narrow;

    impl Mapping for Narrow {
        const COLUMNS: u16 = 0xfff;
        const EXIT: u16 = 1;
        const REJOIN_MS: u32 = 30;
        fn slot(column: u8) -> Option<u8> {
            column.checked_sub(1)
        }
    }

    #[test]
    fn narrow_matrix_selects_and_clears_only_mapped_slots() {
        let mut menu = Menu::<Narrow, 4>::default();
        let mut occupied = [false; COUNT];
        occupied[3] = true;
        let mut sample =
            |top, second, t| menu.sample([top, second, 0, 0], Narrow::COLUMNS, occupied, t);
        assert_eq!(sample(0, 0, 0), None);
        assert_eq!(sample(2, 0, 1), None);
        assert_eq!(sample(0, 0, 2), Some(Choice::Pair(0)));
        assert_eq!(sample(16, 0, 3), None);
        assert_eq!(sample(0, 0, 4), Some(Choice::Reconnect(3)));
        assert_eq!(sample(64, 0, 5), None);
        assert_eq!(sample(0, 0, 6), None);
        assert_eq!(sample(0, 16, 10), None);
        assert_eq!(sample(0, 16, 1009), None);
        assert_eq!(sample(0, 16, 1010), Some(Choice::Forget(3)));
        assert_eq!(sample(0, 0, 1011), None);
        assert_eq!(sample(1, 0, 1012), Some(Choice::Exit));
    }

    #[test]
    fn two_row_menu_expires_a_selection_after_the_configured_rejoin_interval() {
        for delay in [
            1,
            Narrow::REJOIN_MS - 1,
            Narrow::REJOIN_MS,
            Narrow::REJOIN_MS + 1,
        ] {
            let mut menu = Menu::<Narrow, 2>::after_release();
            let start = u32::MAX - 8;
            let columns = Narrow::COLUMNS;
            let occupied = [true; COUNT];
            assert_eq!(menu.sample([2, 0], columns, occupied, start - 1), None);
            assert_eq!(menu.sample([2, 0], columns >> 1, occupied, start), None);
            let now = start.wrapping_add(delay);
            assert_eq!(
                menu.sample([0; 2], columns, occupied, now),
                (delay < Narrow::REJOIN_MS).then_some(Choice::Reconnect(0))
            );
            assert_eq!(menu.sample([0, 2], columns, occupied, now), None);
            assert_eq!(menu.sample([0, 2], 0, occupied, now.wrapping_add(1)), None);
            assert_eq!(
                menu.sample([0, 2], columns, occupied, now.wrapping_add(CLEAR_HOLD_MS)),
                None
            );
        }
    }

    #[test]
    fn docked_menu_accepts_a_two_row_matrix_and_requires_a_stable_link() {
        let mut menu = Menu::<Narrow, 2>::after_release();
        let all = Narrow::COLUMNS;
        let occupied = [false; COUNT];
        assert_eq!(menu.docked([2, 0], all, 0, false, occupied, 1), None);
        assert_eq!(menu.docked([0, 0], all, all, false, occupied, 2), None);
        assert_eq!(
            menu.docked([2, 0], all, all, false, occupied, 3),
            Some(Choice::Pair(0))
        );
    }
}
