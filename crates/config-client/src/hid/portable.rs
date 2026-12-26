use super::{Endpoint, REPORT, check_write, input, output};
use crate::Transport;
use hidapi::{BusType, DeviceInfo, HidApi, HidDevice};
use std::{
    io,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

static DISCOVERY: Mutex<()> = Mutex::new(());

fn endpoint(device: &DeviceInfo) -> Option<Endpoint> {
    if device.usage_page() != config_protocol::USAGE_PAGE
        || device.usage() != config_protocol::USAGE
    {
        return None;
    }
    let usb = match device.bus_type() {
        BusType::Usb => Some((device.vendor_id(), device.product_id())),
        BusType::Bluetooth => None,
        _ => return None,
    };
    Some(Endpoint {
        path: device.path().to_str().ok()?.into(),
        usb,
        bluetooth: usb.is_none(),
        name: device
            .product_string()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

pub fn devices() -> io::Result<Vec<Endpoint>> {
    let _guard = DISCOVERY.lock().unwrap();
    let api = HidApi::new().map_err(io::Error::other)?;
    let mut found: Vec<_> = api.device_list().filter_map(endpoint).collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    Ok(found)
}

pub struct Connection {
    device: HidDevice,
    bluetooth: bool,
}

impl Connection {
    pub fn open(path: &Path) -> io::Result<Self> {
        let _guard = DISCOVERY.lock().unwrap();
        let api = HidApi::new().map_err(io::Error::other)?;
        for device in api.device_list() {
            if let Some(endpoint) = endpoint(device)
                && endpoint.path == path
            {
                return Ok(Self {
                    device: api.open_path(device.path()).map_err(io::Error::other)?,
                    bluetooth: endpoint.bluetooth,
                });
            }
        }
        Err(io::ErrorKind::NotFound.into())
    }
}

impl Transport for Connection {
    fn bluetooth(&self) -> bool {
        self.bluetooth
    }

    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        let mut buffer = [0; REPORT + 1];
        let report = output(self.bluetooth, frame, &mut buffer);
        check_write(
            report.len(),
            self.device.write(report).map_err(io::Error::other)?,
        )
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<[u8; REPORT]>> {
        let deadline = Instant::now() + timeout;
        let mut buffer = [0; REPORT + 1];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let ms = i32::try_from(left.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX);
            let n = self
                .device
                .read_timeout(&mut buffer, ms)
                .map_err(io::Error::other)?;
            if n == 0 {
                return Ok(None);
            }
            if let Some(frame) = input(self.bluetooth, &buffer[..n]) {
                return Ok(Some(frame));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }
}
