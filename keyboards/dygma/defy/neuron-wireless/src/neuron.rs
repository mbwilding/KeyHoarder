use crate::Platform;
use focus_protocol::Focus;

#[derive(Default)]
pub struct Neuron {
    #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
    pub(crate) loader: Option<crate::bootloader::N2<embassy_nrf::nvmc::Nvmc<'static>>>,
    #[cfg(feature = "settings-diagnostics")]
    pub(crate) settings_pages: dygma_device::diagnostic_wire::SettingsPages,
}

impl Neuron {
    #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
    pub fn enable_n2_reboot(&mut self, flash: embassy_nrf::nvmc::Nvmc<'static>) {
        use embassy_nrf::pac;
        if !pac::WDT.runstatus().read().runstatus() {
            let uicr = core::array::from_fn(|i| pac::UICR.nrffw(i).read());
            self.loader = crate::bootloader::N2::probe(flash, uicr);
        }
    }
}

impl Platform for Neuron {
    fn prepare(&mut self, _focus: &mut Focus) {
        #[cfg(all(feature = "first-save", target_arch = "arm"))]
        crate::first_save::boot(_focus, &mut self.loader, self.settings_pages);
        #[cfg(feature = "settings-diagnostics")]
        {
            _focus.settings_pages = self.settings_pages;
        }
    }

    fn session(&mut self, _focus: &mut Focus) {
        #[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
        _focus.set_spi_sampler(crate::diagnostics::live);
    }

    fn loader_available(&self) -> bool {
        #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
        return self.loader.is_some();
        #[cfg(not(all(feature = "n2-reboot", target_arch = "arm")))]
        false
    }

    async fn enter_loader(&mut self) {
        #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
        if let Some(loader) = &mut self.loader {
            use embassy_nrf::pac;
            embassy_time::Timer::after_millis(100).await;
            let status = pac::POWER.usbregstatus().read();
            if status.vbusdetect()
                && status.outputrdy()
                && pac::POWER.events_usbremoved().read() == 0
                && pac::POWER.events_pofwarn().read() == 0
                && pac::USBD.events_usbreset().read() == 0
                && !pac::WDT.runstatus().read().runstatus()
                && loader.request()
            {
                cortex_m::peripheral::SCB::sys_reset();
            }
            self.loader = None;
        }
    }

    #[cfg(feature = "first-save")]
    async fn save(&mut self, _focus: &mut Focus) -> focus_protocol::image::SaveState {
        #[cfg(target_arch = "arm")]
        return crate::first_save::save(_focus, &mut self.loader).await;
        #[cfg(not(target_arch = "arm"))]
        focus_protocol::image::SaveState::Disabled
    }

    #[cfg(feature = "key-confirm")]
    fn now_ms(&self) -> u64 {
        #[cfg(target_arch = "arm")]
        return embassy_time::Instant::now().as_millis();
        #[cfg(not(target_arch = "arm"))]
        0
    }
}
