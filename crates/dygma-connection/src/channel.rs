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

#[derive(Default)]
pub struct Menu(Gesture);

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
    pub fn sample(
        &mut self,
        rows: [u16; 5],
        reported_columns: u16,
        occupied: [bool; 5],
        now_ms: u32,
    ) -> Option<Choice> {
        let previous = core::mem::take(&mut self.0);
        if reported_columns != u16::MAX {
            return None;
        }
        if rows == [0; 5] {
            self.0 = Gesture::Ready;
            if let Gesture::Selecting(column) = previous {
                let id = slot(column)?;
                return Some(if occupied[usize::from(id)] {
                    Choice::Reconnect(id)
                } else {
                    Choice::Pair(id)
                });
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
            if matches!(previous, Gesture::Ready)
                || matches!(previous, Gesture::Selecting(held) if held == column)
            {
                self.0 = Gesture::Selecting(column);
            }
        } else if rows[1] != 0 {
            let id = slot(column)?;
            if !occupied[usize::from(id)] {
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
            if now_ms.wrapping_sub(since) >= 3000 {
                return Some(Choice::Forget(id));
            }
            self.0 = Gesture::Clearing { column, since };
        }
        None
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
