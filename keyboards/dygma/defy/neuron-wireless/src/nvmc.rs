#[cfg(all(feature = "first-save", target_arch = "arm"))]
pub(crate) mod first_save;
#[cfg(feature = "settings-diagnostics")]
mod settings_pages;

/// Flash writes need stable USB power and a stopped watchdog.
#[cfg(all(
    target_arch = "arm",
    any(feature = "first-save", feature = "n2-reboot")
))]
pub(crate) fn powered() -> bool {
    use embassy_nrf::pac;
    let status = pac::POWER.usbregstatus().read();
    status.vbusdetect()
        && status.outputrdy()
        && pac::POWER.events_usbremoved().read() == 0
        && pac::POWER.events_pofwarn().read() == 0
        && pac::USBD.events_usbreset().read() == 0
        && !pac::WDT.runstatus().read().runstatus()
}
