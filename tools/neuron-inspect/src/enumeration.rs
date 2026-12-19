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
    Embassy,
}

fn profile(bytes: &[u8]) -> Option<Profile> {
    if bytes == usb::DEVICE {
        return Some(Profile::Stock);
    }
    // Embassy adds the HID interface association and advertises HID 1.10.
    let mut embassy = usb::DEVICE.to_vec();
    let config = &mut embassy[18..];
    config[2] = 108;
    config[86] = 0x10;
    embassy.splice(18 + 75..18 + 75, [8, 11, 2, 1, 3, 0, 0, 0]);
    (bytes == embassy).then_some(Profile::Embassy)
}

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
        let serial = usb::interfaces(port)?;
        if serial.is_empty()
            || serial == usb::N2_PLACEHOLDER
            || self.serial.as_ref().is_some_and(|s| s != &serial)
            || number(port)? != current
        {
            return Ok(None);
        }
        Ok(Some((current, profile, serial)))
    }

    fn observe(&self, mut wait: impl FnMut() -> bool) -> Option<Profile> {
        let mut previous = None;
        loop {
            let sample = self.sample().ok().flatten();
            if let Some((_, profile, _)) = &sample
                && sample == previous
            {
                return Some(*profile);
            }
            previous = sample;
            if !wait() {
                return None;
            }
        }
    }

    pub fn report(&self, expected: Profile) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        let found = self.observe(|| {
            std::thread::sleep(Duration::from_millis(100));
            Instant::now() < deadline
        });
        match found {
            Some(profile) if profile == expected => format!(
                "Observed the expected {profile:?} application USB profile (35ef:0012) with CDC and HID on the same port. Firmware contents and keyboard operation remain unverified."
            ),
            Some(profile) => format!(
                "Unexpected USB profile on the same port. Observed {profile:?}, expected {expected:?}."
            ),
            None => {
                "Could not confirm application enumeration on the same USB port within 10 seconds."
                    .into()
            }
        }
    }
}

#[cfg(test)]
mod tests;
