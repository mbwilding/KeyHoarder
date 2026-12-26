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
    menu: Option<Menu>,
    occupied: [bool; 5],
    menu_flags: u32,
    early: [u8; 2],
    slot: Option<u8>,
    paired: u8,
    columns: u16,
    selection: u16,
    ready: bool,
    last: Rows,
    menu_key: Rows,
    opened_ms: u32,
    missing_since: [Option<u32>; 2],
    corners_since: Option<u32>,
    reopen: bool,
    forget: Option<u8>,
    digits: Zeroizing<[u8; 6]>,
    count: usize,
    flags: u32,
}

#[derive(Default)]
pub struct Keypad {
    mapped: bool,
    docked: bool,
    state: RefCell<Entry>,
    choice: Signal<NoopRawMutex, Choice>,
    ready: Signal<NoopRawMutex, ()>,
    changed: Signal<NoopRawMutex, ()>,
    usb: Signal<NoopRawMutex, ()>,
    cancelled: Signal<NoopRawMutex, ()>,
}

impl Keypad {
    pub fn docked() -> Self {
        Self {
            docked: true,
            ..Self::mapped()
        }
    }

    pub fn mapped() -> Self {
        Self {
            mapped: true,
            ..Self::default()
        }
    }

    pub fn reopen(&self) -> bool {
        self.state.borrow().reopen
    }

    pub fn temporary() -> Self {
        let mut keypad = Self::default();
        keypad.state.get_mut().slot = Some(0);
        keypad
    }

    pub fn retry_dock_menu(&self) -> bool {
        let mut entry = self.state.borrow_mut();
        if !self.docked || entry.slot.is_none() || entry.menu.is_none() {
            return false;
        }
        entry.rejoin();
        true
    }

    /// Shows a pairing saved while its host stays connected.
    pub fn saved(&self, slot: u8) {
        let mut state = self.state.borrow_mut();
        state.paired |= 1 << slot;
        state.occupied[usize::from(slot)] = true;
    }

    pub async fn choose(&self, occupied: [bool; 5]) -> Choice {
        {
            let mut state = self.state.borrow_mut();
            if let Some(slot) = state.forget.take() {
                return Choice::Forget(slot);
            }
            let paired = occupied
                .iter()
                .rev()
                .fold(0, |mask, &saved| mask << 1 | u8::from(saved));
            let forgotten = state.paired & !paired;
            if self.docked
                && state.reopen
                && matches!(state.phase, Phase::Returning)
                && let Some(slot) = state.slot
                && forgotten & (1 << slot) == 0
            {
                state.paired = paired;
                state.occupied = occupied;
                state.reopen = false;
                state.phase = Phase::Locked;
                self.usb.reset();
                return Choice::Reconnect(slot);
            }
            if matches!(
                state.phase,
                Phase::Returning | Phase::Cancel(Cancel::Escape)
            ) {
                *state = Entry::default();
                self.usb.reset();
                self.cancelled.reset();
                self.changed.reset();
            }
            state.menu_flags = 0;
            state.selection = 0;
            state.slot = None;
            state.paired = paired;
            state.occupied = occupied;
            state.menu = Some(Menu::default());
        }
        self.choice.wait().await
    }

    #[cfg(feature = "dock-trace")]
    pub fn dock_trace(&self, progress: u8) -> [u8; 3] {
        let flags = self.menu_detail();
        [
            b'A' + ((flags >> 2) & 15) as u8,
            b'0' + progress,
            b'0' + (flags & 3) as u8,
        ]
    }

    #[cfg(feature = "ble-config")]
    pub(crate) fn early_presses(&self) -> [u8; 2] {
        self.state.borrow().early
    }

    pub fn menu_detail(&self) -> u32 {
        self.state.borrow().menu_flags | u32::from(self.missing())
    }

    #[cfg(any(not(target_os = "none"), feature = "dock-replay"))]
    pub(crate) fn selector(&self) -> Option<PairingLights> {
        self.docked.then(|| self.lights()).flatten()
    }

    pub(crate) fn advertising(&self) -> Option<PairingLights> {
        (!self.docked).then(|| self.lights()).flatten()
    }

    #[inline(never)]
    fn lights(&self) -> Option<PairingLights> {
        let state = self.state.borrow();
        let reopened = state.slot.filter(|_| state.menu.is_some());
        self.pairing().then(|| PairingLights {
            paired: state.paired,
            entering_code: matches!(
                state.phase,
                Phase::Start | Phase::Collect | Phase::Submitted
            ),
            selected: state.slot.xor(reopened),
            connected: reopened,
        })
    }

    pub(crate) fn pairing(&self) -> bool {
        !matches!(
            self.state.borrow().phase,
            Phase::Drain | Phase::Typing | Phase::Returning
        )
    }

    pub async fn wait_ready(&self) {
        while !self.state.borrow().ready && self.state.borrow().selection == 0 {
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

    /// Whether a host is receiving the keys.
    pub fn connected(&self) -> bool {
        matches!(self.state.borrow().phase, Phase::Drain | Phase::Typing)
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

    #[cfg(any(not(target_os = "none"), feature = "dock-replay"))]
    pub(crate) fn leave_dock(&self) {
        let mut state = self.state.borrow_mut();
        state.digits.zeroize();
        state.menu = None;
        state.phase = Phase::Returning;
        state.reopen = false;
        self.choice.signal(Choice::Exit);
        self.cancelled.signal(());
    }

    pub async fn wait_for_cancel(&self) {
        self.cancelled.wait().await;
    }

    pub async fn wait_for_usb(&self) {
        self.usb.wait().await;
    }

    #[cfg(test)]
    pub(crate) fn filter(&self, rows: Rows, columns: u16, now_ms: u32) -> Rows {
        self.filter_mapped(rows, columns, now_ms, |_| false)
    }

    #[inline(never)]
    pub(crate) fn filter_keyboard(
        &self,
        rows: Rows,
        columns: u16,
        now_ms: u32,
        events: &crate::Events,
    ) -> Rows {
        self.filter_mapped(rows, columns, now_ms, |pos| {
            events.keyboard.borrow().is_pairing_key(pos)
        })
    }

    pub(crate) fn filter_mapped(
        &self,
        mut rows: Rows,
        columns: u16,
        now_ms: u32,
        is_menu: impl Fn(usize) -> bool,
    ) -> Rows {
        let mut entry = self.state.borrow_mut();
        let both = columns == u16::MAX;
        if matches!(entry.phase, Phase::Typing) {
            const CORNERS: u16 = 0x8001;
            if both && rows == [CORNERS, 0, 0, 0, 0] {
                let since = *entry.corners_since.get_or_insert(now_ms);
                if now_ms.wrapping_sub(since) >= 1000 {
                    entry.reopen = false;
                    entry.phase = Phase::Returning;
                }
                return [0; ROWS];
            }
            entry.corners_since = None;
            if self.mapped && (both || self.docked && columns != 0) {
                for (row, &pressed) in rows.iter().enumerate() {
                    let mut down = pressed & columns & !entry.last[row];
                    while down != 0 {
                        let position = row * 16 + down.trailing_zeros() as usize;
                        if is_menu(position) {
                            entry.selection = 1 << (position % 16);
                            entry.menu_key = [0; ROWS];
                            entry.menu_key[row] = entry.selection;
                            entry.reopen = true;
                        }
                        down &= down - 1;
                    }
                }
                if entry.reopen {
                    if rows == [0; ROWS] && columns & entry.selection != 0 {
                        if self.docked {
                            entry.phase = Phase::Locked;
                            entry.reopen = false;
                            entry.menu = Some(Menu::after_release());
                            entry.opened_ms = now_ms;
                            entry.columns = columns;
                            entry.selection = 0;
                        } else {
                            entry.phase = Phase::Returning;
                            self.usb.signal(());
                        }
                    }
                    return [0; ROWS];
                }
            }
            entry.last = rows;
            rows[0] &= !CORNERS;
            return rows;
        }
        if matches!(entry.phase, Phase::Returning) {
            if both && rows == [0; ROWS] {
                self.usb.signal(());
            }
            return [0; ROWS];
        }
        let previous_columns = core::mem::replace(&mut entry.columns, columns);
        let idle = rows == [0; ROWS] && (both || self.docked && columns != 0);
        let occupied = entry.occupied;
        let switching = self.docked && entry.slot.is_some();
        let toggle = switching
            && rows == entry.menu_key
            && rows.iter().any(|row| row & columns & previous_columns != 0);
        if let Some(menu) = &mut entry.menu {
            let choice = if self.docked {
                menu.docked(rows, columns, previous_columns, toggle, occupied, now_ms)
            } else {
                menu.sample(rows, columns, occupied, now_ms)
            };
            let selecting = menu.selecting();
            if self.docked && !switching {
                let new_hand = rows[0] & columns & !previous_columns;
                for (early, mask) in entry.early.iter_mut().zip([0xff, 0xff00]) {
                    if new_hand & mask != 0 {
                        *early = early.saturating_add(1);
                    }
                }
            }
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
            if switching {
                let expired = now_ms.wrapping_sub(entry.opened_ms) >= 15_000;
                if let Some(choice) = choice.or_else(|| expired.then_some(Choice::Exit)) {
                    entry.selection = rows.iter().fold(0, |mask, row| mask | row);
                    entry.menu = None;
                    entry.phase = Phase::Drain;
                    match choice {
                        Choice::Forget(slot) => entry.forget = Some(slot),
                        Choice::Pair(slot) | Choice::Reconnect(slot)
                            if entry.slot != Some(slot) =>
                        {
                            entry.slot = Some(slot);
                        }
                        _ => return [0; ROWS],
                    }
                    entry.phase = Phase::Returning;
                    entry.reopen = true;
                    self.usb.signal(());
                }
                return [0; ROWS];
            }
            if let Some(choice) = choice {
                if let Choice::Pair(slot) | Choice::Reconnect(slot) = choice {
                    entry.slot = Some(slot);
                    if self.docked {
                        entry.selection = rows[0];
                    }
                }
                entry.menu = None;
                entry.ready = idle;
                self.choice.signal(choice);
            }
            return [0; ROWS];
        }
        if self.mapped
            && entry.slot.is_some()
            && matches!(entry.phase, Phase::Locked | Phase::Start | Phase::Collect)
            && rows[0] & columns & 1 != 0
        {
            entry.phase = Phase::Cancel(Cancel::Escape);
            entry.digits.zeroize();
            self.cancelled.signal(());
            return [0; ROWS];
        }
        if matches!(entry.phase, Phase::Locked) {
            let ready = idle;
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
            if idle && columns & entry.selection == entry.selection {
                entry.selection = 0;
                entry.last = rows;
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
    fn rejoin(&mut self) {
        self.menu = None;
        self.phase = Phase::Returning;
        self.reopen = true;
        self.ready = false;
        self.selection = 0;
    }

    fn press(&mut self, rows: Rows) {
        const KEYS: [&[u8; 16]; ROWS] = [
            b".123456..7890..D",
            b"...........789..",
            b"...........4560.",
            b"...........123..",
            b"................",
        ];
        let mut key = None;
        for ((row, last), keys) in rows.into_iter().zip(self.last).zip(KEYS) {
            let pressed = row & !last;
            if pressed == 0 {
                continue;
            }
            if key.is_some() || !pressed.is_power_of_two() {
                self.flags |= entry::IGNORED;
                return;
            }
            key = Some(keys[pressed.trailing_zeros() as usize]);
        }
        match key {
            Some(b'D') if self.count != 0 => {
                self.count -= 1;
                self.digits[self.count] = 0;
                self.flags |= entry::CORRECTED;
            }
            Some(digit @ b'0'..=b'9') if self.count < 6 => {
                self.digits[self.count] = digit;
                self.count += 1;
            }
            Some(b'.') => self.flags |= entry::IGNORED,
            _ => (),
        }
    }
}
