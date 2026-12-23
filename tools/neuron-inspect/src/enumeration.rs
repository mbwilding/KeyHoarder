use super::usb::{self, attribute};
use neuron_inspect::Result;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    Stock,
    /// Earlier Rust builds that kept the stock CDC interface, including the installed one.
    Embassy,
    /// The current Rust application: keyboard and configuration HID, optionally with WebUSB.
    Hid,
}

fn profile(bytes: &[u8]) -> Option<Profile> {
    if bytes == usb::DEVICE {
        return Some(Profile::Stock);
    }
    if bytes == usb::rust_descriptors() || bytes == usb::hid_descriptors() {
        return Some(Profile::Hid);
    }
    // Embassy adds the HID interface association and advertises HID 1.10.
    let mut embassy = usb::DEVICE.to_vec();
    let config = &mut embassy[18..];
    config[2] = 108;
    config[86] = 0x10;
    embassy.splice(18 + 75..18 + 75, [8, 11, 2, 1, 3, 0, 0, 0]);
    if bytes == embassy {
        return Some(Profile::Embassy);
    }
    // Later CDC builds add the configuration interface 3.
    let report = config_protocol::REPORT_DESCRIPTOR.len() as u8;
    embassy[18 + 2] = 148;
    embassy[18 + 4] = 4;
    embassy.extend_from_slice(&[8, 11, 3, 1, 3, 0, 0, 0, 9, 4, 3, 0, 2, 3, 0, 0, 0]);
    embassy.extend_from_slice(&[9, 33, 16, 1, 0, 1, 34, report, 0]);
    embassy.extend_from_slice(&[7, 5, 0x84, 3, 64, 0, 1, 7, 5, 0x02, 3, 64, 0, 1]);
    (bytes == embassy).then_some(Profile::Embassy)
}

fn identity(port: &Path, profile: Profile) -> Result<String> {
    match profile {
        Profile::Hid => usb::hid_interfaces(port),
        Profile::Stock | Profile::Embassy => usb::interfaces(port),
    }
}

#[derive(PartialEq, Eq)]
pub struct Watch {
    port: PathBuf,
    number: u8,
    serial: Option<String>,
}

fn number(port: &Path) -> Result<u8> {
    let n = attribute(port, "devnum")?.parse()?;
    if !(1..=127).contains(&n) {
        return Err("invalid USB device number".into());
    }
    Ok(n)
}

impl Watch {
    pub fn hid(path: &Path) -> Result<Self> {
        let name = path.file_name().ok_or("missing HID name")?;
        Self::from_hid(&Path::new("/sys/class/hidraw").join(name).join("device"))
    }

    fn from_hid(device: &Path) -> Result<Self> {
        let device = fs::canonicalize(device)?;
        let iface = device.parent().ok_or("missing HID interface")?;
        let port = iface.parent().ok_or("missing USB port")?.to_owned();
        let current = number(&port)?;
        if attribute(&port, "idVendor")? != "35ef"
            || attribute(&port, "idProduct")? != "0012"
            || attribute(iface, "bInterfaceNumber")? != "01"
            || profile(&fs::read(port.join("descriptors"))?) != Some(Profile::Hid)
            || fs::read(device.join("report_descriptor"))? != usb::CONFIGURATION
        {
            return Err("expected the Defy configuration interface".into());
        }
        let serial = usb::hid_interfaces(&port)?;
        if serial.is_empty() || serial == usb::N2_PLACEHOLDER || number(&port)? != current {
            return Err("missing or unstable Defy identity".into());
        }
        Ok(Self {
            number: current,
            port,
            serial: Some(serial),
        })
    }

    fn returned(&self, other: &Watch) -> bool {
        self.port == other.port
            && self.serial.is_some()
            && self.serial == other.serial
            && self.number != other.number
    }

    pub fn wait_for_hid(&self, seconds: u64) -> Result<PathBuf> {
        let start = Instant::now();
        stable(
            || {
                for path in config_client::hidraw::devices()? {
                    if let Ok(candidate) = Self::hid(&path)
                        && self.returned(&candidate)
                    {
                        return Ok(Some((path, candidate.number)));
                    }
                }
                Ok(None)
            },
            || {
                std::thread::sleep(Duration::from_millis(150));
                start.elapsed() < Duration::from_secs(seconds)
            },
        )
        .map(|(path, _)| path)
        .ok_or_else(|| {
            format!("The same Defy did not return to wired mode within {seconds} seconds").into()
        })
    }

    pub fn guarded(path: &str) -> Result<Self> {
        let index = path
            .strip_prefix("/dev/ttyACM")
            .ok_or("expected a CDC ACM port")?;
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid CDC ACM index".into());
        }
        let tty = &path[5..];
        let iface = fs::canonicalize(Path::new("/sys/class/tty").join(tty).join("device"))?;
        Self::guarded_interface(&iface, tty)
    }

    fn guarded_interface(iface: &Path, tty: &str) -> Result<Self> {
        let watch = Self::from_interface(iface)?;
        if attribute(&watch.port, "serial")? != usb::N2_PLACEHOLDER
            || attribute(iface, "bInterfaceNumber")? != "00"
            || !usb::acm(iface)?
            || !iface.join("tty").join(tty).is_dir()
            || number(&watch.port)? != watch.number
        {
            return Err("expected the captured N2 bootloader and its CDC interface".into());
        }
        Ok(watch)
    }

    pub fn capture(path: &str) -> Result<Self> {
        let name = Path::new(path).file_name().ok_or("missing tty name")?;
        Self::from_interface(&Path::new("/sys/class/tty").join(name).join("device"))
    }

    fn from_interface(interface: &Path) -> Result<Self> {
        let iface = fs::canonicalize(interface)?;
        let port = iface.parent().ok_or("missing USB port")?.to_owned();
        if attribute(&port, "idVendor")? != "35ef" || attribute(&port, "idProduct")? != "0013" {
            return Err("cannot identify the bootloader USB port".into());
        }
        let serial = if port.join("serial").try_exists()? {
            let id = attribute(&port, "serial")?;
            if id == usb::N2_PLACEHOLDER && fs::read(port.join("descriptors"))? != usb::N2_CAPTURE {
                return Err("unrecognised bootloader with placeholder serial".into());
            }
            Some(id).filter(|s| !s.is_empty() && s != usb::N2_PLACEHOLDER)
        } else {
            None
        };
        Ok(Self {
            number: number(&port)?,
            port,
            serial,
        })
    }

    /// The CDC port of a stock or earlier Rust application.
    pub fn application(path: &str, expected: Profile) -> Result<Self> {
        if expected == Profile::Hid {
            return Err("the Rust application has no CDC port".into());
        }
        let tty = path
            .strip_prefix("/dev/")
            .ok_or("expected /dev/ttyACM port")?;
        let index = tty.strip_prefix("ttyACM").ok_or("expected ttyACM port")?;
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid ttyACM port".into());
        }
        Self::from_application(
            &Path::new("/sys/class/tty").join(tty).join("device"),
            tty,
            expected,
        )
    }

    fn from_application(interface: &Path, tty: &str, expected: Profile) -> Result<Self> {
        let iface = fs::canonicalize(interface)?;
        let port = iface.parent().ok_or("missing USB port")?.to_owned();
        let current = number(&port)?;
        if attribute(&port, "idVendor")? != "35ef"
            || attribute(&port, "idProduct")? != "0012"
            || profile(&fs::read(port.join("descriptors"))?) != Some(expected)
            || attribute(&iface, "bInterfaceNumber")? != "00"
            || !iface.join("tty").join(tty).is_dir()
            || !usb::acm(&iface)?
        {
            return Err("application profile or CDC interface mismatch".into());
        }
        let serial = usb::interfaces(&port)?;
        if serial.is_empty() || serial == usb::N2_PLACEHOLDER || number(&port)? != current {
            return Err("missing or unstable application identity".into());
        }
        Ok(Self {
            port,
            number: current,
            serial: Some(serial),
        })
    }

    fn loader(&self) -> Result<Option<(u8, String)>> {
        let port = &self.port;
        let current = number(port)?;
        if current == self.number
            || attribute(port, "idVendor")? != "35ef"
            || attribute(port, "idProduct")? != "0013"
            || fs::read(port.join("descriptors"))? != usb::N2_CAPTURE
        {
            return Ok(None);
        }
        let serial = attribute(port, "serial")?;
        if serial != usb::N2_PLACEHOLDER && self.serial.as_ref() != Some(&serial) {
            return Ok(None);
        }
        for entry in fs::read_dir(port)? {
            let iface = entry?.path();
            if usb::acm(&iface)?
                && attribute(&iface, "bInterfaceNumber")? == "00"
                && number(port)? == current
            {
                return Ok(Some((current, serial)));
            }
        }
        Ok(None)
    }

    fn serial_path(&self, product: Option<&str>) -> Result<Option<(u8, String)>> {
        let port = &self.port;
        let current = number(port)?;
        if let Some(name) = product {
            if current == self.number
                || attribute(port, "idVendor")? != "35ef"
                || attribute(port, "idProduct")? != "0012"
                || attribute(port, "product")? != name
            {
                return Ok(None);
            }
        } else if self.loader()?.is_none() {
            return Ok(None);
        }
        let mut found = None;
        for entry in fs::read_dir(port)? {
            let iface = entry?.path();
            if !usb::acm(&iface)? || attribute(&iface, "bInterfaceNumber")? != "00" {
                continue;
            }
            for tty in fs::read_dir(iface.join("tty"))? {
                let name = tty?.file_name();
                let name = name.to_str().ok_or("invalid tty name")?;
                if name.starts_with("ttyACM") {
                    if found.is_some() {
                        return Err("multiple Defy update ports".into());
                    }
                    found = Some((current, format!("/dev/{name}")));
                }
            }
        }
        if number(port)? != current {
            return Ok(None);
        }
        Ok(found)
    }

    pub fn wait_for_serial(&self, product: Option<&str>) -> Result<String> {
        let start = Instant::now();
        stable(
            || self.serial_path(product),
            || {
                std::thread::sleep(Duration::from_millis(100));
                start.elapsed() < Duration::from_secs(12)
            },
        )
        .map(|(_, path)| path)
        .ok_or_else(|| "No matching serial interface on the original Defy USB port".into())
    }

    pub fn wait_for_loader(&self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        stable(
            || self.loader(),
            || {
                std::thread::sleep(Duration::from_millis(100));
                Instant::now() < deadline
            },
        )
        .is_some()
    }

    fn sample(&self) -> Result<Option<(u8, Profile, String)>> {
        let port = &self.port;
        let current = number(port)?;
        if current == self.number
            || attribute(port, "idVendor")? != "35ef"
            || attribute(port, "idProduct")? != "0012"
        {
            return Ok(None);
        }
        let Some(profile) = profile(&fs::read(port.join("descriptors"))?) else {
            return Ok(None);
        };
        let serial = identity(port, profile)?;
        if serial.is_empty()
            || serial == usb::N2_PLACEHOLDER
            || self.serial.as_ref().is_some_and(|s| s != &serial)
            || number(port)? != current
        {
            return Ok(None);
        }
        Ok(Some((current, profile, serial)))
    }

    fn observe(&self, wait: impl FnMut() -> bool) -> Option<Profile> {
        stable(|| self.sample(), wait).map(|(_, profile, _)| profile)
    }

    fn capturing(&self) -> Result<bool> {
        Ok(number(&self.port)? != self.number
            && attribute(&self.port, "idVendor")? == "35ef"
            && attribute(&self.port, "idProduct")? == "0012"
            && attribute(&self.port, "product")? == defy_half_loader::backup::protocol::PRODUCT)
    }

    pub fn report(&self, expected: Profile) -> String {
        let start = Instant::now();
        let mut seconds = 10;
        let found = self.observe(|| {
            if expected == Profile::Hid && seconds == 10 && self.capturing().unwrap_or(false) {
                seconds = 205;
            }
            std::thread::sleep(Duration::from_millis(100));
            start.elapsed() < Duration::from_secs(seconds)
        });
        match found {
            Some(profile) if profile == expected => format!(
                "Observed the expected {profile:?} application USB profile (35ef:0012) with its expected interfaces on the same port. Firmware contents and keyboard operation remain unverified."
            ),
            Some(profile) => format!(
                "Unexpected USB profile on the same port. Observed {profile:?}, expected {expected:?}."
            ),
            None => format!(
                "Could not confirm application enumeration on the same USB port within {seconds} seconds."
            ),
        }
    }
}

fn stable<T: PartialEq>(
    mut sample: impl FnMut() -> Result<Option<T>>,
    mut wait: impl FnMut() -> bool,
) -> Option<T> {
    let mut previous = None;
    loop {
        let current = sample().ok().flatten();
        if current.is_some() && current == previous {
            return current;
        }
        previous = current;
        if !wait() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests;
