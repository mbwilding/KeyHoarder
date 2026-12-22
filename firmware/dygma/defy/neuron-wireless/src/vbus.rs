#[cfg(target_arch = "arm")]
use core::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_arch = "arm")]
use embassy_nrf::usb::vbus_detect::{SoftwareVbusDetect, VbusDetect};
pub use usb_composite::SessionPower;
pub use usb_composite::vbus::{EnableGuard, PowerEvents, PowerStatus};

#[cfg(target_arch = "arm")]
pub trait Publish {
    fn publish(self, detector: &SoftwareVbusDetect);
}

#[cfg(target_arch = "arm")]
impl Publish for PowerStatus {
    fn publish(self, detector: &SoftwareVbusDetect) {
        detector.detected(self.present);
        if self.ready {
            detector.ready();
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
