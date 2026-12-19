use core::sync::atomic::{AtomicBool, Ordering};
use core::task::Poll;
#[cfg(target_arch = "arm")]
use embassy_nrf::usb::vbus_detect::{SoftwareVbusDetect, VbusDetect};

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

    #[cfg(target_arch = "arm")]
    pub fn publish(self, detector: &SoftwareVbusDetect) {
        detector.detected(self.present);
        if self.ready {
            detector.ready();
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

#[cfg(target_arch = "arm")]
pub struct StartupVbus<'a, F> {
    detector: &'a SoftwareVbusDetect,
    guard: EnableGuard,
    removed: &'a AtomicBool,
    live: F,
}

#[cfg(target_arch = "arm")]
impl<'a, F> StartupVbus<'a, F> {
    pub fn new(detector: &'a SoftwareVbusDetect, removed: &'a AtomicBool, live: F) -> Self {
        Self {
            detector,
            guard: EnableGuard::default(),
            removed,
            live,
        }
    }
}

#[cfg(target_arch = "arm")]
impl<F: Fn() -> PowerStatus> VbusDetect for StartupVbus<'_, F> {
    fn is_usb_detected(&self) -> bool {
        // The first bus poll after enable must observe any removal during the pullup write.
        self.guard
            .bus_present(self.detector.is_usb_detected(), self.removed, &self.live)
    }

    async fn wait_power_ready(&mut self) -> Result<(), ()> {
        if self.guard.retrying() {
            embassy_futures::yield_now().await;
        }
        let result = self.detector.wait_power_ready().await;
        self.removed.store(false, Ordering::Relaxed);
        // SoftwareVbusDetect retains the registered power waker after success.
        core::future::poll_fn(|_| {
            self.guard
                .poll_finish(result.is_ok(), self.removed, &self.live)
        })
        .await
    }
}

pub trait SessionPower {
    fn begin_session(&self) -> bool;
    fn take_removal(&self) -> bool;
}
