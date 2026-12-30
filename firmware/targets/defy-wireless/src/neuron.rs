use crate::Platform;
use keyboard_settings::Configuration;

#[derive(Default)]
pub struct Neuron<'d> {
    #[cfg(not(all(feature = "n2-reboot", target_arch = "arm")))]
    lifetime: core::marker::PhantomData<&'d ()>,
    #[cfg(feature = "half-probe")]
    pub half_report: Option<[u8; dygma_half_loader::survey::SIZE]>,
    #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
    pub(crate) loader: Option<crate::n2::N2<embassy_nrf::nvmc::Nvmc<'d>>>,
    #[cfg(feature = "settings-diagnostics")]
    pub(crate) settings_pages: dygma_device::diagnostic_wire::SettingsPages,
    #[cfg(all(feature = "first-save", target_arch = "arm"))]
    pub(crate) record: Option<settings_store::Found>,
}

impl<'d> Neuron<'d> {
    #[cfg(all(feature = "radio-trial", feature = "first-save", target_arch = "arm"))]
    pub fn load_bluetooth(
        events: &mut crate::Events,
        flash: &mut embassy_nrf::nvmc::Nvmc<'_>,
    ) -> bool {
        let mut neuron = Self::default();
        neuron.inspect_settings_pages(flash);
        if !matches!(
            neuron.settings_pages,
            dygma_device::diagnostic_wire::SettingsPages::Scanned {
                loader: dygma_device::defy::memory::LOADER,
                ..
            }
        ) {
            return false;
        }
        let mut config = Configuration::new();
        crate::nvmc::store::load(&mut config, flash, &mut neuron.record);
        if !matches!(
            config.save_state,
            keyboard_settings::SaveState::Loaded | keyboard_settings::SaveState::Ready
        ) {
            return false;
        }
        events.load_settings(&mut config);
        true
    }

    #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
    pub fn enable_n2_reboot(&mut self, flash: embassy_nrf::nvmc::Nvmc<'d>) {
        use embassy_nrf::pac;
        if !pac::WDT.runstatus().read().runstatus() {
            let uicr = core::array::from_fn(|i| pac::UICR.nrffw(i).read());
            self.loader = crate::n2::N2::probe(flash, uicr);
        }
    }
}

impl Platform for Neuron<'_> {
    const USB_RELEASE: u16 = dygma_device::defy::usb::RELEASE;
    fn diagnostic<'s>(
        &self,
        kind: config_protocol::Diagnostic,
        _out: &'s mut [u8; config_protocol::MAX_CHUNK],
    ) -> config_protocol::Response<'s> {
        use config_protocol::{Reason, Response};
        match kind {
            #[cfg(feature = "half-probe")]
            config_protocol::Diagnostic::HalfLoaders => {
                let Some(bytes) = self
                    .half_report
                    .as_ref()
                    .filter(|bytes| bytes.len() <= _out.len())
                else {
                    return Response::Rejected(Reason::Unsupported);
                };
                _out[..bytes.len()].copy_from_slice(bytes);
                Response::Table(&_out[..bytes.len()])
            }
            #[cfg(all(feature = "settings-diagnostics", feature = "registration-replay"))]
            config_protocol::Diagnostic::SettingsPages => {
                use config_protocol::Pages;
                use dygma_device::diagnostic_wire::SettingsPages;
                Response::Pages(match self.settings_pages {
                    SettingsPages::Unknown => Pages::Unknown,
                    SettingsPages::ReadFailed => Pages::ReadFailed,
                    SettingsPages::Scanned { loader, blank } => Pages::Scanned { loader, blank },
                })
            }
            #[cfg(feature = "spi-diagnostics")]
            config_protocol::Diagnostic::Spi => {
                #[cfg(target_arch = "arm")]
                let live = Some(crate::diagnostics::live());
                #[cfg(not(target_arch = "arm"))]
                let live = None;
                let len = dygma_split_link::diagnostics::spi_words(live, _out);
                Response::Table(&_out[..len])
            }
            #[allow(unreachable_patterns)]
            _ => Response::Rejected(Reason::Unsupported),
        }
    }

    fn identity(&self) -> usb_composite::Identity {
        const KEYBOARD: keyboards::Keyboard = keyboards::DYGMA_DEFY;
        usb_composite::Identity {
            vendor: KEYBOARD.vendor,
            model: KEYBOARD.model,
            board: "neuron-wireless",
            version: keyboards::VERSION,
            rows: KEYBOARD.rows,
            columns: KEYBOARD.columns,
        }
    }

    fn prepare(&mut self, _config: &mut Configuration) {
        #[cfg(all(feature = "first-save", target_arch = "arm"))]
        crate::nvmc::store::boot(
            _config,
            &mut self.loader,
            self.settings_pages,
            &mut self.record,
        );
    }

    fn loader_available(&self) -> bool {
        #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
        return self.loader.is_some();
        #[cfg(not(all(feature = "n2-reboot", target_arch = "arm")))]
        false
    }

    #[cfg(feature = "half-recovery")]
    fn maintenance(&self) -> Option<usb_composite::service::Policy> {
        #[cfg(all(target_arch = "arm", feature = "key-confirm"))]
        if self.loader_available() && crate::nvmc::powered() {
            return Some(dygma_split_link::maintenance::policy::<
                { !cfg!(feature = "rf-runtime") },
            >());
        }
        None
    }

    #[cfg(feature = "half-recovery")]
    async fn drain_reply(&self) {
        #[cfg(target_arch = "arm")]
        embassy_time::Timer::after_millis(100).await;
    }

    async fn enter_loader(&mut self) {
        #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
        if let Some(loader) = &mut self.loader {
            embassy_time::Timer::after_millis(100).await;
            if crate::nvmc::powered() && loader.request() {
                cortex_m::peripheral::SCB::sys_reset();
            }
            self.loader = None;
        }
    }

    #[cfg(feature = "first-save")]
    async fn save(&mut self, _config: &mut Configuration) -> keyboard_settings::SaveState {
        #[cfg(target_arch = "arm")]
        return crate::nvmc::store::save(_config, &mut self.loader, &mut self.record).await;
        #[cfg(not(target_arch = "arm"))]
        keyboard_settings::SaveState::Disabled
    }

    #[cfg(feature = "key-confirm")]
    fn now_ms(&self) -> u64 {
        #[cfg(target_arch = "arm")]
        return embassy_time::Instant::now().as_millis();
        #[cfg(not(target_arch = "arm"))]
        0
    }
}
