//! Linux hidraw transport. It finds the configuration collection by its report descriptor, so no
//! native HID library is needed. Access needs a udev rule or group permission for the device.

use super::Transport;
use config_protocol::{BLE_DESCRIPTOR, BLE_ID, BLE_REPORT, REPORT};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const O_NONBLOCK: i32 = 0o4000;

/// Hidraw nodes whose report descriptor opens the configuration collection.
pub fn find(class: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(class) else {
        return Ok(found);
    };
    for entry in entries {
        let entry = entry?;
        let descriptor = entry.path().join("device/report_descriptor");
        let Ok(bytes) = fs::read(&descriptor) else {
            continue;
        };
        if bytes == config_protocol::REPORT_DESCRIPTOR || bytes.ends_with(BLE_DESCRIPTOR) {
            found.push(Path::new("/dev").join(entry.file_name()));
        }
    }
    found.sort();
    Ok(found)
}

pub fn devices() -> io::Result<Vec<PathBuf>> {
    find(Path::new("/sys/class/hidraw"))
}

fn event(path: &Path) -> Option<String> {
    let uevent = Path::new("/sys/class/hidraw")
        .join(path.file_name()?)
        .join("device/uevent");
    fs::read_to_string(uevent).ok()
}

pub fn usb_id(path: &Path) -> Option<(u16, u16)> {
    parse_usb_id(&event(path)?)
}

pub fn bluetooth_name(path: &Path) -> Option<String> {
    parse_bluetooth_name(&event(path)?).map(str::to_owned)
}

pub(crate) fn parse_bluetooth_name(event: &str) -> Option<&str> {
    if !event.lines().any(|line| line.starts_with("HID_ID=0005:")) {
        return None;
    }
    event
        .lines()
        .find_map(|l| l.strip_prefix("HID_NAME="))
        .filter(|s| !s.trim().is_empty())
}

pub(crate) fn parse_usb_id(uevent: &str) -> Option<(u16, u16)> {
    let id = uevent
        .lines()
        .find_map(|l| l.strip_prefix("HID_ID=0003:"))?;
    let mut parts = id.split(':');
    let mut next = || u32::from_str_radix(parts.next()?, 16).ok()?.try_into().ok();
    Some((next()?, next()?))
}

pub struct Hidraw(File, bool);

impl Hidraw {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(path)?;
        let descriptor = Path::new("/sys/class/hidraw")
            .join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?)
            .join("device/report_descriptor");
        let mut device = Self(file, fs::read(descriptor)?.ends_with(BLE_DESCRIPTOR));
        let mut stale = [0u8; REPORT];
        while matches!(device.0.read(&mut stale), Ok(n) if n > 0) {}
        Ok(device)
    }
}

impl Transport for Hidraw {
    fn bluetooth(&self) -> bool {
        self.1
    }
    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        let mut report = [0u8; REPORT + 1];
        report[1..].copy_from_slice(frame);
        let report = if self.1 {
            report[0] = BLE_ID;
            &report[..BLE_REPORT + 1]
        } else {
            &report[..]
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.0.write(report) {
                Ok(n) if n == report.len() => return Ok(()),
                Ok(_) => return Err(io::ErrorKind::WriteZero.into()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<[u8; REPORT]>> {
        let deadline = Instant::now() + timeout;
        let mut frame = [0u8; REPORT];
        loop {
            match self.0.read(&mut frame) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) if self.1 && n == BLE_REPORT + 1 && frame[0] == BLE_ID => {
                    frame.copy_within(1..n, 0);
                    return Ok(Some(frame));
                }
                Ok(REPORT) if !self.1 => return Ok(Some(frame)),
                Ok(_) if Instant::now() >= deadline => return Ok(None),
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
    }
}
