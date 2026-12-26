use core::cell::Cell;
use keyboard_links::Port;

const WINDOW_MS: u64 = 30_000;

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Idle,
    Waiting(u64),
    Confirmed(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyStatus {
    KeyRequired,
    Waiting,
    Confirmed,
}

#[derive(Default)]
pub struct BootKey {
    phase: Cell<Phase>,
    port: Cell<Option<Port>>,
    held: Cell<bool>,
    suppressed: Cell<bool>,
}

impl BootKey {
    pub fn cancel(&self) {
        self.phase.set(Phase::Idle);
    }

    pub fn connected(&self) -> bool {
        self.port.get().is_some()
    }

    fn phase(&self, now: u64) -> Phase {
        match self.phase.get() {
            Phase::Waiting(start) | Phase::Confirmed(start)
                if now.wrapping_sub(start) >= WINDOW_MS =>
            {
                self.cancel();
                Phase::Idle
            }
            phase => phase,
        }
    }

    pub fn sample(&self, left: Option<Port>, first_row: &mut u16, clock: impl FnOnce() -> u64) {
        self.sample_mask(left, first_row, 1, clock);
    }

    pub fn sample_mask(
        &self,
        port: Option<Port>,
        first_row: &mut u16,
        mask: u16,
        clock: impl FnOnce() -> u64,
    ) {
        if self.port.replace(port) != port {
            self.cancel();
            self.suppressed.set(false);
        }
        let down = *first_row & mask != 0;
        let was_down = self.held.replace(down);
        if !down {
            self.suppressed.set(false);
        } else if !was_down && let Phase::Waiting(start) = self.phase.get() {
            let now = clock();
            if now > start && matches!(self.phase(now), Phase::Waiting(_)) {
                self.phase.set(Phase::Confirmed(start));
                self.suppressed.set(true);
            }
        }
        if self.suppressed.get() {
            *first_row &= !mask;
        }
    }

    pub fn status(&self, now: u64) -> KeyStatus {
        match self.phase(now) {
            Phase::Idle => KeyStatus::KeyRequired,
            Phase::Waiting(_) => KeyStatus::Waiting,
            Phase::Confirmed(_) => KeyStatus::Confirmed,
        }
    }

    /// Starts waiting for a fresh press of the confirmation key.
    pub fn arm(&self, now: u64) -> bool {
        let ready =
            matches!(self.phase(now), Phase::Idle) && self.port.get().is_some() && !self.held.get();
        if ready {
            self.phase.set(Phase::Waiting(now));
        } else {
            self.cancel();
        }
        ready
    }

    /// True once, after the key confirmed an armed request.
    pub fn confirm(&self, now: u64) -> bool {
        let confirmed = matches!(self.phase(now), Phase::Confirmed(_));
        self.cancel();
        confirmed
    }
}
