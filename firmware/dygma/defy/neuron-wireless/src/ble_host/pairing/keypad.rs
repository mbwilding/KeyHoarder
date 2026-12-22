use core::cell::RefCell;
use dygma_connection::channel::{Choice, Menu};
use dygma_device::defy::trial::{entry, menu};
use dygma_protocol::ROWS;
use dygma_split_link::half_lighting::PairingLights;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use zeroize::{Zeroize, Zeroizing};

type Rows = [u16; ROWS];
const RECONNECT_MS: u32 = dygma_split_link::wired::DISCONNECT_MS;

#[derive(Default)]
enum Phase {
    #[default]
    Locked,
    Start,
    Collect,
    Submitted,
    Drain,
    Typing,
    Returning,
    Cancel(Cancel),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    Escape,
    Disconnected(u8),
    Invalid,
}

#[derive(Default)]
struct Entry {
    phase: Phase,
    menu: Option<(Menu, [bool; 5])>,
    menu_flags: u32,
    slot: Option<u8>,
    paired: u8,
    columns: u16,
    ready: bool,
    last: Rows,
    missing_since: [Option<u32>; 2],
    corners_since: Option<u32>,
    digits: Zeroizing<[u8; 6]>,
    count: usize,
    flags: u32,
}

#[derive(Default)]
pub struct Keypad {
    state: RefCell<Entry>,
    choice: Signal<NoopRawMutex, Choice>,
    ready: Signal<NoopRawMutex, ()>,
    changed: Signal<NoopRawMutex, ()>,
    usb: Signal<NoopRawMutex, ()>,
}

impl Keypad {
    pub fn temporary() -> Self {
        let mut keypad = Self::default();
        keypad.state.get_mut().slot = Some(0);
        keypad
    }

    pub async fn choose(&self, occupied: [bool; 5]) -> Choice {
        {
            let mut state = self.state.borrow_mut();
            state.menu_flags = 0;
            state.slot = None;
            state.paired = occupied
                .iter()
                .rev()
                .fold(0, |mask, &saved| mask << 1 | u8::from(saved));
            state.menu = Some((Menu::default(), occupied));
        }
        self.choice.wait().await
    }

    pub fn menu_detail(&self) -> u32 {
        self.state.borrow().menu_flags | u32::from(self.missing())
    }

    pub(crate) fn advertising(&self) -> Option<PairingLights> {
        self.pairing().then(|| {
            let state = self.state.borrow();
            PairingLights {
                paired: state.paired,
                selected: state.slot,
            }
        })
    }

    pub(crate) fn pairing(&self) -> bool {
        !matches!(
            self.state.borrow().phase,
            Phase::Drain | Phase::Typing | Phase::Returning
        )
    }

    pub async fn wait_ready(&self) {
        while !self.state.borrow().ready {
            self.ready.wait().await;
        }
    }

    pub fn missing(&self) -> u8 {
        let columns = self.state.borrow().columns;
        u8::from(columns & 0xff == 0) | (u8::from(columns & 0xff00 == 0) << 1)
    }

    pub fn timeout_stage(&self) -> u32 {
        let entry = self.state.borrow();
        match entry.phase {
            Phase::Locked => entry::REQUEST,
            Phase::Start => entry::INITIAL_RELEASE,
            Phase::Collect if entry.count == 0 => entry::EMPTY,
            Phase::Collect if entry.count == 6 => entry::FINAL_RELEASE,
            Phase::Collect => entry::INCOMPLETE,
            Phase::Submitted => entry::SUBMITTED,
            _ => 0,
        }
    }

    pub fn timeout_detail(&self) -> u32 {
        let state = self.state.borrow();
        self.timeout_stage() | (state.count as u32) << 8 | state.flags
    }

    pub fn request(&self) {
        let mut state = self.state.borrow_mut();
        if matches!(state.phase, Phase::Locked) {
            state.phase = if state.ready {
                Phase::Collect
            } else {
                Phase::Start
            };
        }
    }

    pub async fn answer(&self) -> Result<Zeroizing<[u8; 6]>, Cancel> {
        self.changed.wait().await;
        let mut state = self.state.borrow_mut();
        match state.phase {
            Phase::Submitted => Ok(core::mem::take(&mut state.digits)),
            Phase::Cancel(reason) => Err(reason),
            _ => Err(Cancel::Invalid),
        }
    }

    pub fn unlock(&self) -> bool {
        let mut state = self.state.borrow_mut();
        if !matches!(state.phase, Phase::Submitted) {
            return false;
        }
        state.phase = Phase::Drain;
        true
    }

    pub fn resume(&self) -> bool {
        let mut state = self.state.borrow_mut();
        if !matches!(state.phase, Phase::Locked) {
            return false;
        }
        state.phase = Phase::Drain;
        true
    }

    pub async fn wait_for_usb(&self) {
        self.usb.wait().await;
    }

    pub(crate) fn filter(&self, mut rows: Rows, columns: u16, now_ms: u32) -> Rows {
        let mut entry = self.state.borrow_mut();
        let both = columns == u16::MAX;
        if matches!(entry.phase, Phase::Typing) {
            const CORNERS: u16 = 0x8001;
            if both && rows == [CORNERS, 0, 0, 0, 0] {
                let since = *entry.corners_since.get_or_insert(now_ms);
                if now_ms.wrapping_sub(since) >= 1000 {
                    entry.phase = Phase::Returning;
                }
                return [0; ROWS];
            }
            entry.corners_since = None;
            rows[0] &= !CORNERS;
            return rows;
        }
        if matches!(entry.phase, Phase::Returning) {
            if both && rows == [0; ROWS] {
                self.usb.signal(());
            }
            return [0; ROWS];
        }
        entry.columns = columns;
        if let Some((menu, occupied)) = &mut entry.menu {
            let choice = menu.sample(rows, columns, *occupied, now_ms);
            let selecting = menu.selecting();
            if both && rows == [0; ROWS] {
                entry.menu_flags |= menu::READY;
            } else if rows != [0; ROWS] {
                entry.menu_flags |= menu::PRESSED;
            }
            if !both && entry.menu_flags & menu::READY != 0 {
                entry.menu_flags |= menu::INTERRUPTED;
            }
            if selecting {
                entry.menu_flags |= menu::SELECTING;
            }
            if let Some(choice) = choice {
                if let Choice::Pair(slot) | Choice::Reconnect(slot) = choice {
                    entry.slot = Some(slot);
                }
                entry.menu = None;
                entry.ready = both && rows == [0; ROWS];
                self.choice.signal(choice);
            }
            return [0; ROWS];
        }
        if matches!(entry.phase, Phase::Locked) {
            let ready = both && rows == [0; ROWS];
            if ready && !entry.ready {
                self.ready.signal(());
            }
            entry.ready = ready;
            return [0; ROWS];
        }
        if matches!(entry.phase, Phase::Submitted | Phase::Cancel(_)) {
            return [0; ROWS];
        }
        if matches!(entry.phase, Phase::Drain) {
            if both && rows == [0; ROWS] {
                entry.phase = Phase::Typing;
            }
            return [0; ROWS];
        }
        let mut lost = 0;
        for (i, since) in entry.missing_since.iter_mut().enumerate() {
            if since.is_some_and(|t| now_ms.wrapping_sub(t) >= RECONNECT_MS) {
                lost |= 1 << i;
            }
            if columns & (0xff << (i * 8)) != 0 {
                *since = None;
            } else {
                since.get_or_insert(now_ms);
            }
        }
        if lost != 0 || rows[0] & columns & 1 != 0 {
            entry.phase = Phase::Cancel(if lost != 0 {
                Cancel::Disconnected(lost)
            } else {
                Cancel::Escape
            });
            entry.digits.zeroize();
            self.changed.signal(());
            return [0; ROWS];
        }
        // Losing a scanner clears its matrix. Only a new report can release its keys.
        for (row, previous) in rows.iter_mut().zip(entry.last) {
            *row = (*row & columns) | (previous & !columns);
        }
        let released = both && rows == [0; ROWS];
        match entry.phase {
            Phase::Start if released => entry.phase = Phase::Collect,
            Phase::Start if rows != [0; ROWS] => entry.flags |= entry::EARLY,
            Phase::Collect if released && entry.count == 6 => {
                entry.phase = Phase::Submitted;
                self.changed.signal(());
            }
            Phase::Collect => entry.press(rows),
            _ => (),
        }
        entry.last = rows;
        [0; ROWS]
    }
}

impl Entry {
    fn press(&mut self, rows: Rows) {
        let top = rows[0] & !self.last[0];
        if rows[1..].iter().any(|&row| row != 0) || top.count_ones() > 1 {
            self.flags |= entry::IGNORED;
        }
        if top == 1 << 15 && self.count != 0 {
            self.count -= 1;
            self.digits[self.count] = 0;
            self.flags |= entry::CORRECTED;
        } else if top.is_power_of_two() && self.count < 6 {
            self.digits[self.count] = match top.trailing_zeros() as u8 {
                n @ 1..=6 => b'0' + n,
                n @ 9..=11 => b'0' + n - 2,
                12 => b'0',
                _ => {
                    self.flags |= entry::IGNORED;
                    return;
                }
            };
            self.count += 1;
        }
    }
}
