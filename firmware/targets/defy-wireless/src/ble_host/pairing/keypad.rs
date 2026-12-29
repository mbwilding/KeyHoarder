use core::cell::RefCell;
use dygma_connection::channel::{Choice, Menu};
use dygma_device::defy::trial::menu;
use dygma_protocol::ROWS;
use dygma_split_link::half_lighting::PairingLights;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use keyboard_bluetooth::slots::{Command, command};

type Rows = [u16; ROWS];

#[derive(Default)]
enum Phase {
    #[default]
    Locked,
    Drain,
    Typing,
    Returning,
    Cancelled,
}

#[derive(Default)]
struct Entry {
    phase: Phase,
    armed: bool,
    exiting: bool,
    flashed: Option<(u8, u32)>,
    now: u32,
    menu: Option<Menu>,
    occupied: [bool; 5],
    menu_flags: u32,
    slot: Option<u8>,
    paired: u8,
    columns: u16,
    selection: u16,
    ready: bool,
    last: Rows,
    menu_key: Rows,
    opened_ms: u32,
    corners_since: Option<u32>,
    reopen: bool,
    forget: Option<u8>,
}

#[derive(Default)]
pub struct Keypad {
    direct: bool,
    clear: Signal<NoopRawMutex, u8>,
    mapped: bool,
    docked: bool,
    state: RefCell<Entry>,
    choice: Signal<NoopRawMutex, Choice>,
    ready: Signal<NoopRawMutex, ()>,
    usb: Signal<NoopRawMutex, ()>,
    cancelled: Signal<NoopRawMutex, ()>,
}

impl Keypad {
    pub fn direct(docked: bool) -> Self {
        Self {
            direct: true,
            docked,
            ..Self::default()
        }
    }

    pub(crate) fn lights_state(&self) -> crate::bridge::BluetoothState {
        let state = self.state.borrow();
        crate::bridge::BluetoothState {
            saved: state.occupied,
            slot: state.slot,
            connected: Self::connected_phase(&state),
            wireless: self.direct,
            flash: state.flashed.and_then(|(i, at)| {
                let elapsed = state.now.wrapping_sub(at);
                (elapsed < 600).then_some((i, elapsed % 300 < 150))
            }),
        }
    }

    pub fn is_direct(&self) -> bool {
        self.direct
    }

    pub fn start(&self, occupied: [bool; 5], selected: u8, action: u8) {
        if !self.direct {
            return;
        }
        self.state.borrow_mut().occupied = occupied;
        if self.docked {
            if occupied[usize::from(selected)] {
                self.choice.signal(Choice::Reconnect(selected));
            }
        } else if let Some(index) = self.choice_for(action) {
            self.choice.signal(index);
        } else {
            self.choice.signal(Choice::Exit);
        }
    }

    fn choice_for(&self, action: u8) -> Option<Choice> {
        let state = self.state.borrow();
        Some(match command(action, state.slot, state.occupied)? {
            Command::Select(i) if state.occupied[usize::from(i)] => Choice::Reconnect(i),
            Command::Select(i) => Choice::Pair(i),
            Command::Clear(i) => Choice::Forget(i),
            Command::Disconnect => Choice::Exit,
        })
    }

    fn request(&self, action: u8) {
        let Some(next) = self.choice_for(action) else {
            return;
        };
        let mut state = self.state.borrow_mut();
        if matches!(state.phase, Phase::Returning | Phase::Cancelled) || state.exiting {
            return;
        }
        if let Choice::Forget(i) = next
            && let Some(active) = state.slot
            && active != i
        {
            if Self::connected_phase(&state) {
                self.clear.signal(i);
                return;
            }
            state.forget = Some(i);
        } else {
            self.choice.signal(next);
        }
        if state.slot.is_some() {
            if Self::connected_phase(&state) {
                state.phase = Phase::Returning;
                self.usb.signal(());
            } else {
                state.phase = Phase::Cancelled;
                self.cancelled.signal(());
            }
        }
    }

    fn connected_phase(state: &Entry) -> bool {
        matches!(state.phase, Phase::Drain | Phase::Typing)
    }

    pub fn has_choice(&self) -> bool {
        self.choice.signaled()
    }

    pub async fn wait_clear(&self) -> u8 {
        self.clear.wait().await
    }

    pub fn cleared(&self, i: u8) {
        let mut state = self.state.borrow_mut();
        state.occupied[usize::from(i)] = false;
        state.flashed = Some((i, state.now));
    }

    pub fn ended(&self, saved: [bool; 5]) {
        let mut state = self.state.borrow_mut();
        let previous = state.slot.take();
        if let Some(slot) = self.clear.try_take() {
            state.forget = Some(slot);
        }
        state.occupied = saved;
        state.phase = Phase::Locked;
        self.cancelled.reset();
        self.usb.reset();
        if state.exiting {
            self.choice.signal(Choice::Exit);
        } else if !self.choice.signaled() {
            if let Some(slot) =
                previous.filter(|&i| !saved[usize::from(i)] && state.forget.is_some())
            {
                self.choice.signal(Choice::Pair(slot));
            } else if let Some(slot) = previous.filter(|&i| saved[usize::from(i)]) {
                self.choice.signal(Choice::Reconnect(slot));
            } else if !self.docked {
                self.choice.signal(Choice::Exit);
            }
        }
    }

    async fn direct_choice(&self) -> Choice {
        if let Some(i) = self.state.borrow_mut().forget.take() {
            return Choice::Forget(i);
        }
        loop {
            let choice = self.choice.wait().await;
            let mut state = self.state.borrow_mut();
            match choice {
                Choice::Exit if self.docked && !state.exiting => continue,
                Choice::Pair(i) | Choice::Reconnect(i) => state.slot = Some(i),
                _ => (),
            }
            return choice;
        }
    }

    fn scan(&self, rows: Rows, columns: u16, now: u32, events: &crate::Events) -> Rows {
        if let Some(request) = events.keyboard.borrow_mut().take_bluetooth() {
            self.request(request.action);
        }
        let mut state = self.state.borrow_mut();
        state.now = now;
        state.columns = columns;
        let idle = rows == [0; ROWS] && (columns == u16::MAX || self.docked && columns != 0);
        if idle && !state.armed {
            state.armed = true;
            state.ready = true;
            self.ready.signal(());
        }
        if matches!(state.phase, Phase::Drain) {
            if idle {
                state.phase = Phase::Typing;
            }
            return [0; ROWS];
        }
        if !state.armed || matches!(state.phase, Phase::Returning | Phase::Cancelled) {
            return [0; ROWS];
        }
        rows
    }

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
        if self.direct {
            self.state.borrow_mut().occupied = occupied;
            return self.direct_choice().await;
        }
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
            if matches!(state.phase, Phase::Returning | Phase::Cancelled) {
                *state = Entry::default();
                self.usb.reset();
                self.cancelled.reset();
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
        if self.direct {
            return None;
        }
        let state = self.state.borrow();
        let reopened = state.slot.filter(|_| state.menu.is_some());
        self.pairing().then(|| PairingLights {
            paired: state.paired,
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

    /// Whether a host is receiving the keys.
    pub fn connected(&self) -> bool {
        matches!(self.state.borrow().phase, Phase::Drain | Phase::Typing)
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
        state.exiting = true;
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
        if self.direct {
            return self.scan(rows, columns, now_ms, events);
        }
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
            && matches!(entry.phase, Phase::Locked)
            && rows[0] & columns & 1 != 0
        {
            entry.phase = Phase::Cancelled;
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
        if matches!(entry.phase, Phase::Drain) {
            if idle && columns & entry.selection == entry.selection {
                entry.selection = 0;
                entry.last = rows;
                entry.phase = Phase::Typing;
            }
            return [0; ROWS];
        }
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
}
