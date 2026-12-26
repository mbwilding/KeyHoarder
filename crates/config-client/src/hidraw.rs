//! Linux hidraw transport. It finds the configuration collection by its report descriptor, so no
//! native HID library is needed. Access needs a udev rule or group permission for the device.

use super::{
    Transport,
    hid::{Endpoint, check_write, input, output},
};
use config_protocol::{BLE_DESCRIPTOR, REPORT, REPORT_DESCRIPTOR};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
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

pub fn endpoints() -> io::Result<Vec<Endpoint>> {
    Ok(devices()?
        .into_iter()
        .filter_map(|path| {
            let event = event(&path)?;
            let usb = parse_usb_id(&event);
            let bluetooth = event.lines().any(|line| line.starts_with("HID_ID=0005:"));
            (usb.is_some() || bluetooth).then(|| Endpoint {
                path,
                usb,
                bluetooth,
                name: parse_bluetooth_name(&event).map(str::to_owned),
            })
        })
        .collect())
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
    fn wait_for_input(&self, deadline: Instant) -> io::Result<bool> {
        let mut fds = [PollFd::new(&self.0, PollFlags::IN)];
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let timeout = Timespec::try_from(left).map_err(|_| io::ErrorKind::InvalidInput)?;
            match poll(&mut fds, Some(&timeout)) {
                Ok(n) => return Ok(n > 0),
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(false)
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(path)?;
        let descriptor = Path::new("/sys/class/hidraw")
            .join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?)
            .join("device/report_descriptor");
        let descriptor = fs::read(descriptor)?;
        let bluetooth = descriptor.ends_with(BLE_DESCRIPTOR);
        if !bluetooth && descriptor != REPORT_DESCRIPTOR {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut device = Self(file, bluetooth);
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
        let mut buffer = [0; REPORT + 1];
        let report = output(self.1, frame, &mut buffer);
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.0.write(report) {
                Ok(n) => return check_write(report.len(), n),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<[u8; REPORT]>> {
        let deadline = Instant::now() + timeout;
        let mut buffer = [0; REPORT + 1];
        loop {
            match self.0.read(&mut buffer) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    if let Some(frame) = input(self.1, &buffer[..n]) {
                        return Ok(Some(frame));
                    }
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if !self.wait_for_input(deadline)? {
                        return Ok(None);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[test]
fn pending_read_wakes_for_configuration_and_skips_typing_reports() {
    use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
    let (client, keyboard) = UnixDatagram::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let mut hid = Hidraw(File::from(OwnedFd::from(client)), true);
    assert_eq!(hid.read(Duration::from_millis(1)).unwrap(), None);
    let writer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(2));
        keyboard.send(&[1; 8]).unwrap();
        let mut buffer = [0; REPORT + 1];
        keyboard
            .send(output(true, &[7; REPORT], &mut buffer))
            .unwrap();
    });
    let frame = hid.read(Duration::from_secs(1)).unwrap().unwrap();
    writer.join().unwrap();
    assert_eq!(
        frame[..config_protocol::BLE_REPORT],
        [7; config_protocol::BLE_REPORT]
    );
}
