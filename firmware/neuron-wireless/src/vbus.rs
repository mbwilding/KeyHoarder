use core::sync::atomic::{AtomicBool, Ordering};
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

    pub fn finish(
        &self,
        success: bool,
        removed: &AtomicBool,
        live: impl FnOnce() -> PowerStatus,
    ) -> bool {
        removed.store(false, Ordering::Relaxed);
        if success && live().ready && !removed.load(Ordering::Relaxed) {
            self.0.set(Phase::CheckPullup);
            true
        } else {
            self.0.set(Phase::Failed);
            false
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
pub struct StartupVbus<'a, D, F> {
    detector: D,
    guard: EnableGuard,
    removed: &'a AtomicBool,
    live: F,
}

#[cfg(target_arch = "arm")]
impl<'a, D, F> StartupVbus<'a, D, F> {
    pub fn new(detector: D, removed: &'a AtomicBool, live: F) -> Self {
        Self {
            detector,
            guard: EnableGuard::default(),
            removed,
            live,
        }
    }
}

#[cfg(target_arch = "arm")]
impl<D: VbusDetect, F: Fn() -> PowerStatus> VbusDetect for StartupVbus<'_, D, F> {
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
        self.guard
            .finish(result.is_ok(), self.removed, &self.live)
            .then_some(())
            .ok_or(())
    }
}
