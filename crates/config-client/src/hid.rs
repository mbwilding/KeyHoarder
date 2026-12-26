//! Native HID configuration collections and report framing.

use config_protocol::{BLE_ID, BLE_REPORT, REPORT};
use std::{io, path::PathBuf};

#[cfg(target_os = "linux")]
pub use crate::hidraw::{Hidraw as Connection, endpoints as devices};
#[cfg(any(windows, target_os = "macos"))]
mod portable;
#[cfg(any(windows, target_os = "macos"))]
pub use portable::{Connection, devices};

#[derive(Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub path: PathBuf,
    pub usb: Option<(u16, u16)>,
    pub name: Option<String>,
    pub bluetooth: bool,
}

#[cfg(any(windows, target_os = "macos", test))]
fn configuration_path(path: &std::ffi::CStr, page: u16, usage: u16) -> Option<PathBuf> {
    if page != config_protocol::USAGE_PAGE || usage != config_protocol::USAGE || path.is_empty() {
        return None;
    }
    Some(path.to_str().ok()?.into())
}

pub(crate) fn output<'a>(
    bluetooth: bool,
    frame: &[u8; REPORT],
    buffer: &'a mut [u8; REPORT + 1],
) -> &'a [u8] {
    buffer[0] = if bluetooth { BLE_ID } else { 0 };
    let len = if bluetooth { BLE_REPORT } else { REPORT };
    buffer[1..=len].copy_from_slice(&frame[..len]);
    &buffer[..=len]
}

pub(crate) fn input(bluetooth: bool, report: &[u8]) -> Option<[u8; REPORT]> {
    if !bluetooth {
        return report.try_into().ok();
    }
    let [BLE_ID, payload @ ..] = report else {
        return None;
    };
    if payload.len() != BLE_REPORT {
        return None;
    }
    let mut frame = [0; REPORT];
    frame[..BLE_REPORT].copy_from_slice(payload);
    Some(frame)
}

pub(crate) fn check_write(expected: usize, written: usize) -> io::Result<()> {
    if written != expected {
        return Err(io::ErrorKind::WriteZero.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addressable_configuration_collections_can_be_opened() {
        use config_protocol::{USAGE, USAGE_PAGE};
        for path in [c"DevSrvsID:4294967809", cr"\\?\hid#vid_3297&pid_1977&mi_02"] {
            assert_eq!(
                configuration_path(path, USAGE_PAGE, USAGE),
                Some(PathBuf::from(path.to_str().unwrap()))
            );
            assert_eq!(configuration_path(path, 1, 6), None);
            assert_eq!(configuration_path(path, USAGE_PAGE, USAGE + 1), None);
        }
        assert_eq!(configuration_path(c"", USAGE_PAGE, USAGE), None);
        assert_eq!(configuration_path(c"\xff", USAGE_PAGE, USAGE), None);
    }

    #[test]
    fn unnumbered_usb_reports_use_a_zero_prefix_only_on_write() {
        let frame = [42; REPORT];
        let mut buffer = [255; REPORT + 1];
        let report = output(false, &frame, &mut buffer);
        assert_eq!(report[0], 0);
        assert_eq!(input(false, &report[1..]), Some(frame));
        assert_eq!(input(false, report), None);
        assert_eq!(input(false, &frame[..REPORT - 1]), None);
        assert!(check_write(report.len(), REPORT).is_err());
        assert!(check_write(report.len(), REPORT + 1).is_ok());
    }

    #[test]
    fn bluetooth_keeps_the_report_id_and_ignores_other_collections() {
        let frame = [42; REPORT];
        let mut buffer = [0; REPORT + 1];
        let report = output(true, &frame, &mut buffer);
        assert_eq!(report.len(), BLE_REPORT + 1);
        assert_eq!(report[0], BLE_ID);
        let accepted = input(true, report).unwrap();
        assert_eq!(accepted[..BLE_REPORT], frame[..BLE_REPORT]);
        assert!(accepted[BLE_REPORT..].iter().all(|&v| v == 0));
        assert_eq!(input(true, &report[..BLE_REPORT]), None);
        assert_eq!(input(true, &[1; BLE_REPORT + 1]), None);
        assert_eq!(input(true, &[BLE_ID; REPORT]), None);
    }
}
