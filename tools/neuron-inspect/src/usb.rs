use neuron_inspect::Result;
use std::{fs, path::Path};

pub use dygma_device::defy::usb::{
    LOADER_DESCRIPTORS as N2_CAPTURE, LOADER_SERIAL as N2_PLACEHOLDER,
};
pub const DEVICE: &[u8] = dygma_device::defy::usb::DESCRIPTORS;
pub const HID: &[u8] = dygma_device::defy::usb::REPORT_DESCRIPTOR;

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
            "02" => {
                for node in fs::read_dir(iface)? {
                    let report = node?.path().join("report_descriptor");
                    if report.is_file() && fs::read(report)? == HID {
                        hid = true;
                    }
                }
            }
            _ => {}
        }
    }
    if !hid || !cdc {
        return Err("missing stock HID descriptor or CDC ACM binding".into());
    }
    attribute(dir, "serial")
}
