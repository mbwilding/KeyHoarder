#[cfg(feature = "settings-diagnostics")]
mod settings_pages;
#[cfg(all(feature = "first-save", target_arch = "arm"))]
pub(crate) mod store;

#[cfg(any(test, all(target_arch = "arm", feature = "n2-reboot")))]
struct Power {
    vbus: bool,
    removed: bool,
    warning: bool,
    reset: bool,
    watchdog: bool,
    ready: bool,
    usb_active: bool,
}

#[cfg(any(test, all(target_arch = "arm", feature = "n2-reboot")))]
impl Power {
    fn check<const PEERS: bool>(&self) -> Result<(), u32> {
        use dygma_device::defy::trial::storage;
        match () {
            _ if !self.vbus => Err(storage::NO_VBUS),
            _ if self.removed => Err(storage::REMOVED),
            _ if self.warning => Err(storage::POWER_WARNING),
            _ if self.reset => Err(storage::USB_RESET),
            _ if self.watchdog => Err(storage::WATCHDOG),
            // OUTPUTRDY belongs to the USB transceiver, which stays off in Bluetooth mode.
            _ if PEERS && self.usb_active => Err(storage::USB_ACTIVE),
            _ if !PEERS && !self.ready => Err(storage::USB_NOT_READY),
            _ => Ok(()),
        }
    }
}

#[cfg(all(
    target_arch = "arm",
    any(feature = "first-save", feature = "n2-reboot")
))]
pub(crate) fn power_check<const PEERS: bool>() -> Result<(), u32> {
    use embassy_nrf::pac;
    let status = pac::POWER.usbregstatus().read();
    Power {
        vbus: status.vbusdetect(),
        ready: status.outputrdy(),
        removed: pac::POWER.events_usbremoved().read() != 0,
        warning: pac::POWER.events_pofwarn().read() != 0,
        reset: pac::USBD.events_usbreset().read() != 0,
        watchdog: pac::WDT.runstatus().read().runstatus(),
        usb_active: PEERS
            && (pac::USBD.enable().read().enable() || pac::USBD.usbpullup().read().connect()),
    }
    .check::<PEERS>()
}

#[cfg(all(target_arch = "arm", feature = "n2-reboot"))]
pub(crate) fn powered() -> bool {
    power_check::<false>().is_ok()
}

#[test]
fn bluetooth_requires_cable_power_with_usb_data_off() {
    for bits in 0u8..128 {
        let power = Power {
            vbus: bits & 1 != 0,
            removed: bits & 2 != 0,
            warning: bits & 4 != 0,
            reset: bits & 8 != 0,
            watchdog: bits & 16 != 0,
            ready: bits & 32 != 0,
            usb_active: bits & 64 != 0,
        };
        assert_eq!(power.check::<false>().is_ok(), matches!(bits, 33 | 97));
        assert_eq!(power.check::<true>().is_ok(), matches!(bits, 1 | 33));
    }
}

#[cfg(any(test, all(feature = "first-save", target_arch = "arm")))]
pub(crate) fn contains<const PEERS: bool>(offset: u32, len: usize) -> bool {
    use dygma_device::defy::memory::{BONDS, SETTINGS, SETTINGS_START};
    let range = if PEERS {
        BONDS
    } else {
        SETTINGS_START..SETTINGS
    };
    offset >= range.start
        && (offset as usize)
            .checked_add(len)
            .is_some_and(|end| end <= range.end as usize)
}

#[cfg(test)]
#[test]
fn settings_and_bonds_cannot_cross_each_others_boundaries() {
    use dygma_device::defy::memory::{BONDS, PAGE, SETTINGS, SETTINGS_START};
    assert!(contains::<true>(BONDS.start, (PAGE * 3) as usize));
    assert!(contains::<false>(
        SETTINGS_START,
        (SETTINGS - SETTINGS_START) as usize
    ));
    for (at, len) in [
        (BONDS.start - 4, 4),
        (BONDS.end - 4, 8),
        (SETTINGS_START, 4),
        (BONDS.start, usize::MAX),
    ] {
        assert!(!contains::<true>(at, len));
    }
    for (at, len) in [
        (BONDS.start, 4),
        (BONDS.end - 4, 8),
        (SETTINGS, 4),
        (SETTINGS_START, usize::MAX),
    ] {
        assert!(!contains::<false>(at, len));
    }
}
