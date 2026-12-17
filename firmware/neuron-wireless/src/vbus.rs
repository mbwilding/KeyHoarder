use core::sync::atomic::{AtomicBool, Ordering};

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
    pub fn publish(self, detector: &embassy_nrf::usb::vbus_detect::SoftwareVbusDetect) {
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
