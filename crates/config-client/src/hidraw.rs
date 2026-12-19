//! Linux hidraw transport. It finds the configuration collection by its report descriptor, so no
//! native HID library is needed. Access needs a udev rule or group permission for the device.

use super::Transport;
use config_protocol::REPORT;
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
        if bytes.starts_with(&config_protocol::REPORT_DESCRIPTOR[..3]) {
            found.push(Path::new("/dev").join(entry.file_name()));
        }
    }
    found.sort();
    Ok(found)
}

pub fn devices() -> io::Result<Vec<PathBuf>> {
    find(Path::new("/sys/class/hidraw"))
}

pub struct Hidraw(File);

impl Hidraw {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(path)?;
        let mut device = Self(file);
        let mut stale = [0u8; REPORT];
        while matches!(device.0.read(&mut stale), Ok(n) if n > 0) {}
        Ok(device)
    }
}

impl Transport for Hidraw {
    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        let mut report = [0u8; REPORT + 1];
        report[1..].copy_from_slice(frame);
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.0.write(&report) {
                Ok(_) => return Ok(()),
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
                Ok(REPORT) => return Ok(Some(frame)),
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
