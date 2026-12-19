use core::sync::atomic::{AtomicBool, Ordering};
use core::task::Poll;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerEvents {
    pub removed: bool,
    pub detected: bool,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerStatus {
    pub present: bool,
    pub ready: bool,
}

impl PowerStatus {
    pub fn new(present: bool, output_ready: bool) -> Self {
        Self {
            present,
            ready: present && output_ready,
        }
    }
}

impl PowerEvents {
    pub fn handle(
        self,
        removed: &AtomicBool,
        acknowledge: impl FnOnce(Self),
        status: impl FnOnce() -> PowerStatus,
    ) -> Option<PowerStatus> {
        if !self.removed && !self.detected && !self.ready {
            return None;
        }
        if self.removed {
            removed.store(true, Ordering::Relaxed);
        }
        acknowledge(self);
        Some(status())
    }
}

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Idle,
    Failed,
    CheckPullup,
    Retry,
}

#[derive(Default)]
pub struct EnableGuard(core::cell::Cell<Phase>);

impl EnableGuard {
    pub fn retrying(&self) -> bool {
        matches!(self.0.get(), Phase::Retry)
    }

    pub fn poll_finish(
        &self,
        success: bool,
        removed: &AtomicBool,
        live: impl FnOnce() -> PowerStatus,
    ) -> Poll<Result<(), ()>> {
        let status = live();
        if !success || !status.present || removed.load(Ordering::Relaxed) {
            self.0.set(Phase::Failed);
            Poll::Ready(Err(()))
        } else if status.ready {
            self.0.set(Phase::CheckPullup);
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    }

    pub fn bus_present(
        &self,
        present: bool,
        removed: &AtomicBool,
        live: impl FnOnce() -> PowerStatus,
    ) -> bool {
        match self.0.get() {
            Phase::Idle => present,
            Phase::Retry => present && live().present,
            Phase::CheckPullup if present && live().ready && !removed.load(Ordering::Relaxed) => {
                self.0.set(Phase::Idle);
                true
            }
            Phase::Failed | Phase::CheckPullup => {
                self.0.set(Phase::Retry);
                false
            }
        }
    }
}
