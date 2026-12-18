//! Replay of the active Bluetooth layer with passkey entry and idle wake excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Ignore,
    Reset,
    Exit,
    Switch(u8),
}

pub fn select(address: u8, state: u8, current: u8, advertising: bool) -> Selection {
    let edge = state & 3;
    let target = match address {
        0 | 9 if edge == 2 => return Selection::Reset,
        1..=5 if edge == 1 => address - 1,
        10..=14 if edge == 1 => address - 10,
        _ => return Selection::Ignore,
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
