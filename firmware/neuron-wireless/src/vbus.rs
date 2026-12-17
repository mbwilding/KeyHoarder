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

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Failed,
    CheckPullup,
}

#[derive(Default)]
pub struct EnableGuard(core::cell::Cell<Phase>);

impl EnableGuard {
    pub fn finish(
        &self,
        success: bool,
        removed: &AtomicBool,
        ready: impl FnOnce() -> bool,
    ) -> bool {
        removed.store(false, Ordering::Relaxed);
        if success && ready() && !removed.load(Ordering::Relaxed) {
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
        ready: impl FnOnce() -> bool,
    ) -> bool {
        match self.0.replace(Phase::Idle) {
            Phase::Idle => present,
            Phase::Failed => false,
            Phase::CheckPullup => present && ready() && !removed.load(Ordering::Relaxed),
        }
    }
}

#[cfg(target_arch = "arm")]
pub struct StartupVbus<'a, D, F> {
    detector: D,
    guard: EnableGuard,
    removed: &'a AtomicBool,
    ready: F,
}

#[cfg(target_arch = "arm")]
impl<'a, D, F> StartupVbus<'a, D, F> {
    pub fn new(detector: D, removed: &'a AtomicBool, ready: F) -> Self {
        Self {
            detector,
            guard: EnableGuard::default(),
            removed,
            ready,
        }
    }
}

#[cfg(target_arch = "arm")]
impl<D: VbusDetect, F: Fn() -> bool> VbusDetect for StartupVbus<'_, D, F> {
    fn is_usb_detected(&self) -> bool {
        // The first bus poll after enable must observe any removal during the pullup write.
        self.guard
            .bus_present(self.detector.is_usb_detected(), self.removed, &self.ready)
    }

    async fn wait_power_ready(&mut self) -> Result<(), ()> {
        let result = self.detector.wait_power_ready().await;
        self.guard
            .finish(result.is_ok(), self.removed, &self.ready)
            .then_some(())
            .ok_or(())
    }
}
