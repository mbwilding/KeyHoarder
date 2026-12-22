#[cfg(feature = "settings-diagnostics")]
mod settings_pages;
#[cfg(all(feature = "first-save", target_arch = "arm"))]
pub(crate) mod store;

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

#[cfg(any(test, all(feature = "first-save", target_arch = "arm")))]
fn contains<const PEERS: bool>(offset: u32, len: usize) -> bool {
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
