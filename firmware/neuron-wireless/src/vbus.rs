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
pub struct EnableFailure(core::cell::Cell<bool>);

impl EnableFailure {
    pub fn record(&self) {
        self.0.set(true);
    }

    pub fn bus_present(&self, present: bool) -> bool {
        !self.0.replace(false) && present
    }
}

#[cfg(target_arch = "arm")]
pub struct StartupVbus<D> {
    detector: D,
    failure: EnableFailure,
}

#[cfg(target_arch = "arm")]
impl<D> StartupVbus<D> {
    pub fn new(detector: D) -> Self {
        Self {
            detector,
            failure: EnableFailure::default(),
        }
    }
}

#[cfg(target_arch = "arm")]
impl<D: VbusDetect> VbusDetect for StartupVbus<D> {
    fn is_usb_detected(&self) -> bool {
        // The next Bus::poll must observe removal even if power has already returned.
        self.failure.bus_present(self.detector.is_usb_detected())
    }

    async fn wait_power_ready(&mut self) -> Result<(), ()> {
        let result = self.detector.wait_power_ready().await;
        if result.is_err() {
            self.failure.record();
        }
        result
    }
}
