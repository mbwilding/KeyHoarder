use neuron_inspect::Result;
use std::{fs, path::Path};

pub use dygma_device::defy::usb::{
    LOADER_DESCRIPTORS as N2_CAPTURE, LOADER_SERIAL as N2_PLACEHOLDER,
};
pub const DEVICE: &[u8] = dygma_device::defy::usb::DESCRIPTORS;
pub const HID: &[u8] = dygma_device::defy::usb::REPORT_DESCRIPTOR;
/// The stock report descriptor without vendor report 5, served on the Rust keyboard interface.
pub const KEYBOARD: &[u8] = HID.split_at(200).0;
pub const CONFIGURATION: &[u8] = config_protocol::REPORT_DESCRIPTOR;

/// The Rust application: the stock device descriptor, then keyboard HID on interface 0 (IN 0x81)
/// and configuration HID on interface 1 (IN 0x82, OUT 0x01), each behind an association.
pub fn rust_descriptors() -> Vec<u8> {
    let hid = |len: usize| [9, 33, 0x10, 1, 0, 1, 34, len as u8, (len >> 8) as u8];
    let mut config = vec![9, 2, 0, 0, 2, 1, 0, 0xe0, 250];
    config.extend_from_slice(&[8, 11, 0, 1, 3, 0, 0, 0, 9, 4, 0, 0, 1, 3, 0, 0, 0]);
    config.extend_from_slice(&hid(KEYBOARD.len()));
    config.extend_from_slice(&[7, 5, 0x81, 3, 64, 0, 1]);
    config.extend_from_slice(&[8, 11, 1, 1, 3, 0, 0, 0, 9, 4, 1, 0, 2, 3, 0, 0, 0]);
    config.extend_from_slice(&hid(CONFIGURATION.len()));
    config.extend_from_slice(&[7, 5, 0x82, 3, 64, 0, 1, 7, 5, 0x01, 3, 64, 0, 1]);
    let total = config.len() as u16;
    config[2..4].copy_from_slice(&total.to_le_bytes());
    let mut bytes = DEVICE[..18].to_vec();
    bytes.extend_from_slice(&config);
    bytes
}

pub fn attribute(dir: &Path, name: &str) -> Result<String> {
    Ok(fs::read_to_string(dir.join(name))?.trim().to_owned())
}

pub(super) fn acm(iface: &Path) -> Result<bool> {
    let tty = iface.join("tty");
    if !tty.is_dir()
        || attribute(iface, "bInterfaceClass")? != "02"
        || attribute(iface, "bInterfaceSubClass")? != "02"
    {
        return Ok(false);
    }
    for entry in fs::read_dir(tty)? {
        if entry?.file_name().to_string_lossy().starts_with("ttyACM") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn reports(iface: &Path) -> Result<Vec<Vec<u8>>> {
    let mut found = Vec::new();
    for node in fs::read_dir(iface)? {
        let report = node?.path().join("report_descriptor");
        if report.is_file() {
            found.push(fs::read(report)?);
        }
    }
    Ok(found)
}

/// Requires the Rust interfaces: both HID report descriptors and no CDC ACM binding.
pub fn hid_interfaces(dir: &Path) -> Result<String> {
    let mut keyboard = false;
    let mut configuration = false;
    for entry in fs::read_dir(dir)? {
        let iface = entry?.path();
        if !iface.join("bInterfaceNumber").is_file() {
            continue;
        }
        if acm(&iface)? {
            return Err("unexpected CDC ACM binding on the Rust application".into());
        }
        let reports = reports(&iface)?;
        match attribute(&iface, "bInterfaceNumber")?.as_str() {
            "00" => keyboard = reports.iter().any(|r| r == KEYBOARD),
            "01" => configuration = reports.iter().any(|r| r == CONFIGURATION),
            _ => {}
        }
    }
    if !keyboard || !configuration {
        return Err("missing Rust keyboard or configuration HID descriptor".into());
    }
    attribute(dir, "serial")
}

/// Requires the stock interfaces: CDC ACM on interface 0 and the stock HID on interface 2.
pub fn interfaces(dir: &Path) -> Result<String> {
    let mut hid = false;
    let mut cdc = false;
    for entry in fs::read_dir(dir)? {
        let iface = entry?.path();
        if !iface.join("bInterfaceNumber").is_file() {
            continue;
        }
        match attribute(&iface, "bInterfaceNumber")?.as_str() {
            "00" => cdc = acm(&iface)?,
            "02" => hid = reports(&iface)?.iter().any(|r| r == HID),
            _ => {}
        }
    }
    if !hid || !cdc {
        return Err("missing stock HID descriptor or CDC ACM binding".into());
    }
    attribute(dir, "serial")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_descriptors_match_the_composite_build() {
        let bytes = rust_descriptors();
        assert_eq!(&bytes[..18], &DEVICE[..18]);
        assert_eq!(
            &bytes[18..],
            [
                9, 2, 82, 0, 2, 1, 0, 224, 250, 8, 11, 0, 1, 3, 0, 0, 0, 9, 4, 0, 0, 1, 3, 0, 0, 0,
                9, 33, 16, 1, 0, 1, 34, 200, 0, 7, 5, 129, 3, 64, 0, 1, 8, 11, 1, 1, 3, 0, 0, 0, 9,
                4, 1, 0, 2, 3, 0, 0, 0, 9, 33, 16, 1, 0, 1, 34, 32, 0, 7, 5, 130, 3, 64, 0, 1, 7,
                5, 1, 3, 64, 0, 1
            ]
        );
    }
}
