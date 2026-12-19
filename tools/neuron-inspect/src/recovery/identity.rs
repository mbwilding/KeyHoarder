use super::{Mode, Result, attribute, detect};
use neuron_inspect::{bootloader::N2_USB, sha256_hex};
use std::{fs, path::Path};

pub(super) const N2_CAPTURE: &[u8; 93] =
    include_bytes!("../../../../fixtures/defy-usb/bootloader-descriptors.bin");
pub(super) const N2_PLACEHOLDER: &str = "000000000000";

fn revision(bytes: &[u8], mode: Mode) -> Result<u16> {
    let pid = match mode {
        Mode::Application => 0x12,
        Mode::Bootloader => 0x13,
        Mode::Absent => return Err("missing USB device".into()),
    };
    if bytes.len() < 18 || bytes[..2] != [18, 1] || bytes[8..12] != [0xef, 0x35, pid, 0] {
        return Err("USB device descriptor conflicts with observed mode".into());
    }
    let mut rest = &bytes[18..];
    if bytes[17] == 0 {
        return Err("missing USB configuration".into());
    }
    for _ in 0..bytes[17] {
        if rest.len() < 9 || rest[..2] != [9, 2] {
            return Err("missing USB configuration descriptor".into());
        }
        let length = u16::from_le_bytes([rest[2], rest[3]]) as usize;
        if length < 9 || length > rest.len() {
            return Err("invalid USB configuration length".into());
        }
        let mut fields = &rest[9..length];
        while !fields.is_empty() {
            let size = fields[0] as usize;
            if size < 2 || size > fields.len() {
                return Err("invalid nested USB descriptor length".into());
            }
            fields = &fields[size..];
        }
        rest = &rest[length..];
    }
    if !rest.is_empty() {
        return Err("unexpected trailing USB descriptor data".into());
    }
    Ok(u16::from_le_bytes([bytes[12], bytes[13]]))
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

pub(super) fn bound(port: &Path) -> Result<bool> {
    for entry in fs::read_dir(port)? {
        let iface = entry?.path();
        if iface.join("bInterfaceNumber").is_file() && acm(&iface)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn describe(port: &Path, mode: Mode) -> Result<bool> {
    let bytes = fs::read(port.join("descriptors"))?;
    let bcd = revision(&bytes, mode)?;
    println!(
        "USB 35ef:{:04x}, bcdDevice {bcd:04x}, descriptor SHA256 {}",
        u16::from_le_bytes([bytes[10], bytes[11]]),
        sha256_hex(&bytes)
    );
    let matched = bytes == N2_CAPTURE;
    if matched {
        println!(
            "All 93 descriptor bytes match the historical N2 USB output. The build and erase limit remain unknown."
        );
    } else if bytes.starts_with(&N2_USB) {
        println!(
            "Only the 18 byte device descriptor matches historical N2. The configuration differs."
        );
    }
    Ok(matched)
}

pub(super) fn identify(root: &Path) -> Result<()> {
    let (port, mode) = detect(root)?.ok_or("no Defy Wireless USB device detected")?;
    let historical = describe(&port, mode)?;
    if !bound(&port)? {
        return Err("device enumerated without a confirmed CDC ACM binding".into());
    }
    println!("CDC ACM interface bound. USB revision does not establish bootloader version.");
    if mode == Mode::Application {
        super::application(&port)?;
        println!("Stock application descriptors match. No bootloader observed.");
    } else {
        if historical
            && port.join("serial").try_exists()?
            && attribute(&port, "serial")? == N2_PLACEHOLDER
        {
            println!("Historical N2 placeholder serial. No unique device identity.");
        }
        println!("Bootloader USB candidate only. Build, flash layout and recovery are unverified.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_mode_and_incomplete_configuration_descriptors() {
        let mut bytes = crate::DEVICE.to_vec();
        assert_eq!(revision(&bytes, Mode::Application).unwrap(), 0x0100);
        assert!(revision(&bytes, Mode::Bootloader).is_err());
        bytes[10] = 0x13;
        assert_eq!(revision(&bytes, Mode::Bootloader).unwrap(), 0x0100);
        for n in 0..bytes.len() {
            assert!(revision(&bytes[..n], Mode::Bootloader).is_err());
        }
        bytes[27] = 0;
        assert!(revision(&bytes, Mode::Bootloader).is_err());
    }
}
