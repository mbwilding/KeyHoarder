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

pub use keyboard_bluetooth::menu::{CLEAR_HOLD_MS, Choice};
pub type Menu = keyboard_bluetooth::menu::Menu<Columns, 5>;

#[derive(Default)]
pub struct Columns;

impl keyboard_bluetooth::menu::Mapping for Columns {
    const REJOIN_MS: u32 = dygma_split_link::wired::REJOIN_MS;
    const COLUMNS: u16 = u16::MAX;
    const EXIT: u16 = 1 | (1 << 9);

    fn slot(column: u8) -> Option<u8> {
        slot(column)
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
