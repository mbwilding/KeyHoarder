//! Defy Bluetooth channels and the stock timing replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Ignore,
    Reset,
    Exit,
    Switch(u8),
}

fn slot(column: u8) -> Option<u8> {
    match column {
        1..=5 => Some(column - 1),
        10..=14 => Some(column - 10),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Pair(u8),
    Reconnect(u8),
    Forget(u8),
    Exit,
}

/// Stock asks for three seconds.
pub const CLEAR_HOLD_MS: u32 = 1000;

#[derive(Default)]
pub struct Menu {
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

impl Menu {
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
        rows: [u16; 5],
        columns: u16,
        previous_columns: u16,
        toggle: bool,
        occupied: [bool; 5],
        now_ms: u32,
    ) -> Option<Choice> {
        let previous = core::mem::take(&mut self.gesture);
        if columns != 0 && rows == [0; 5] {
            self.gesture = Gesture::Ready;
            return None;
        }
        if toggle && matches!(previous, Gesture::Ready) {
            return Some(Choice::Exit);
        }
        if let [0, below, 0, 0, 0] = rows
            && below & columns & previous_columns != 0
        {
            return self.clearing(below, previous, occupied, now_ms);
        }
        let [top, 0, 0, 0, 0] = rows else { return None };
        if !matches!(previous, Gesture::Ready)
            || !top.is_power_of_two()
            || top & columns & previous_columns == 0
        {
            return None;
        }
        let column = top.trailing_zeros() as u8;
        if matches!(column, 0 | 9) {
            return Some(Choice::Exit);
        }
        let id = slot(column)?;
        Some(Self::chosen(id, occupied))
    }

    fn chosen(id: u8, occupied: [bool; 5]) -> Choice {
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
        occupied: [bool; 5],
        now_ms: u32,
    ) -> Option<Choice> {
        let column = row.trailing_zeros() as u8;
        let id = slot(column)?;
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
        rows: [u16; 5],
        reported_columns: u16,
        occupied: [bool; 5],
        now_ms: u32,
    ) -> Option<Choice> {
        use dygma_split_link::wired::REJOIN_MS;
        if self
            .interrupted
            .is_some_and(|start| now_ms.wrapping_sub(start) >= REJOIN_MS)
        {
            self.gesture = Gesture::WaitForRelease;
        }
        if reported_columns != u16::MAX {
            if self.selecting() {
                self.interrupted.get_or_insert(now_ms);
            } else {
                self.gesture = Gesture::WaitForRelease;
            }
            return None;
        }
        self.interrupted = None;
        let previous = core::mem::take(&mut self.gesture);
        if rows == [0; 5] {
            self.gesture = Gesture::Ready;
            if let Gesture::Selecting(column) = previous {
                let id = slot(column)?;
                return Some(Self::chosen(id, occupied));
            }
            return None;
        }
        if rows.iter().map(|row| row.count_ones()).sum::<u32>() != 1 {
            return None;
        }
        let column = (rows[0] | rows[1]).trailing_zeros() as u8;
        if rows[0] != 0 {
            if matches!(column, 0 | 9) && matches!(previous, Gesture::Ready) {
                return Some(Choice::Exit);
            }
            if slot(column).is_some()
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

#[test]
fn selection_requires_a_fresh_release_and_forgetting_cannot_span_a_rejoin() {
    use dygma_split_link::wired::REJOIN_MS;
    let start = u32::MAX - 3;
    for delay in [1, REJOIN_MS - 1, REJOIN_MS, 1000] {
        let mut menu = Menu::default();
        let mut sample = |top, below, mask, elapsed| {
            menu.sample(
                [top, below, 0, 0, 0],
                mask,
                [true; 5],
                start.wrapping_add(elapsed),
            )
        };
        let both = u16::MAX;
        assert_eq!(sample(0, 0, both, 0), None);
        assert_eq!(sample(2, 0, both, 1), None);
        assert_eq!(sample(0, 0, 0xff00, 2), None);
        assert_eq!(sample(0, 0, 0xff00, 1 + delay), None);
        assert_eq!(
            sample(0, 0, both, 2 + delay),
            (delay < REJOIN_MS).then_some(Choice::Reconnect(0))
        );
        assert_eq!(sample(0, 2, both, 1100), None);
        assert_eq!(sample(0, 2, 0xff, 4099), None);
        assert_eq!(sample(0, 2, both, 4100), None);
        assert_eq!(sample(0, 2, both, 7100), None);
    }
}

#[derive(Default)]
pub struct StockHolds {
    pub started: [u32; 5],
}

impl StockHolds {
    pub fn request(&mut self, address: u8, state: u8, now: u32) -> Option<u8> {
        if address >> 4 != 1 || state & 2 == 0 {
            return None;
        }
        let id = slot(address & 15)?;
        let start = &mut self.started[id as usize];
        if state & 1 == 0 {
            *start = now;
        }
        // Stock widens millis() before subtraction, including at rollover.
        (u64::from(now).wrapping_sub(u64::from(*start)) >= 3000).then_some(id)
    }
}

pub fn select(address: u8, state: u8, current: u8, advertising: bool) -> Selection {
    if matches!(address, 0 | 9) && state & 3 == 2 {
        return Selection::Reset;
    }
    let Some(target) = slot(address).filter(|_| state & 3 == 1) else {
        return Selection::Ignore;
    };
    if current != target {
        Selection::Switch(target)
    } else if advertising {
        Selection::Ignore
    } else {
        Selection::Exit
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    ClearConnection,
    ShowChannel(u8),
    RefreshLighting,
    UpdateName,
    StopAdvertising,
    Wait(u16),
    Commit(u8),
    Flush,
    UpdateAddress,
    Disconnect,
    ConfigureGap,
    ConfigureAdvertising,
    Advertise { filtered: bool },
}

impl Selection {
    pub async fn run<E>(
        self,
        referenced: [bool; 5],
        mut perform: impl AsyncFnMut(Operation) -> Result<(), E>,
    ) -> Result<(), E> {
        use Operation::*;
        const SETTLE: Operation = Wait(200);
        let Self::Switch(channel @ 0..=4) = self else {
            return Ok(());
        };
        for op in [
            ClearConnection,
            ShowChannel(channel),
            RefreshLighting,
            UpdateName,
            StopAdvertising,
            SETTLE,
            Commit(channel),
            Flush,
            UpdateAddress,
            SETTLE,
            Disconnect,
            SETTLE,
            ConfigureGap,
            SETTLE,
            StopAdvertising,
            ConfigureAdvertising,
            SETTLE,
            Advertise {
                filtered: referenced[channel as usize],
            },
        ] {
            perform(op).await?;
        }
        Ok(())
    }
}
