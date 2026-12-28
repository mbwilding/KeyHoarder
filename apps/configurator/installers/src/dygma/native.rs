//! Desktop install: a thread finds the loader's serial port and runs the script on it.

use super::{focus, refused};
use dygma_neuron_loader::{Image, Op, Stage, reply, script};
use std::io::Write;
use std::time::{Duration, Instant};

fn wired_usb() -> (u16, u16) {
    let board = &keyboards::DYGMA_DEFY_WIRED;
    (board.usb_vendor, board.usb_product)
}

pub fn install_wired_halves(
    scanner: &[u8],
    progress: impl FnMut(focus::Step),
) -> Result<(), String> {
    embassy_futures::block_on(super::stock::wired(scanner, progress)).map_err(|error| match error {
        super::stock::Failure::Stopped(reason)
        | super::stock::Failure::Recovery(reason)
        | super::stock::Failure::RetryChooser(reason) => reason,
        super::stock::Failure::Permission => "Serial access denied.".to_owned(),
    })
}

fn port(usb: (u16, u16)) -> Result<Option<String>, String> {
    let candidates = serialport::available_ports().map_err(|_| "Cannot list serial ports.")?;
    let ports = candidates
        .into_iter()
        .filter_map(|p| {
            let serialport::SerialPortType::UsbPort(info) = p.port_type else {
                return None;
            };
            let id = (info.vid, info.pid);
            (id == wired_usb()
                || crate::targets().any(|t| {
                    t.profile.driver == crate::Driver::FocusN2
                        && [t.usb(), t.loader()].contains(&id)
                }))
            .then_some((id, p.port_name))
        })
        .collect::<Vec<_>>();
    select_port(usb, &ports)
}

fn select_port(usb: (u16, u16), ports: &[((u16, u16), String)]) -> Result<Option<String>, String> {
    let mut matches = ports.iter().filter(|(id, name)| {
        !name.strip_prefix("/dev/tty.").is_some_and(|suffix| {
            ports
                .iter()
                .any(|(other, alias)| id == other && alias.strip_prefix("/dev/cu.") == Some(suffix))
        })
    });
    let Some((id, name)) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err("Connect only the keyboard you want to install.".into());
    }
    Ok((*id == usb).then(|| name.clone()))
}

pub(super) enum Port {
    Focus,
    Loader { automatic: bool },
}

pub(super) struct Link {
    serial: Box<dyn serialport::SerialPort>,
    start: Instant,
}

impl Link {
    pub(super) async fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.serial
            .write_all(data)
            .and_then(|_| self.serial.flush())
            .map_err(|_| "Serial write failed.".into())
    }
    pub(super) async fn request(&mut self, packet: &[u8], seconds: u8) -> Result<String, String> {
        self.write(packet).await?;
        let end = Instant::now() + Duration::from_secs(seconds.into());
        let mut bytes = Vec::new();
        let mut data = [0; 1024];
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("Stock reply timed out.".into());
            }
            self.serial.set_timeout(left).map_err(|e| e.to_string())?;
            let n = self
                .serial
                .read(&mut data)
                .map_err(|_| "Could not read the stock keyboard.")?;
            if n == 0 {
                return Err("Stock keyboard disconnected.".into());
            }
            bytes.extend_from_slice(&data[..n]);
            if let Some(response) = focus::frame(&bytes, packet == b"help\n")? {
                return Ok(response.to_owned());
            }
        }
    }
    pub(super) async fn chunk(&mut self, seconds: u8) -> Result<Vec<u8>, String> {
        self.serial
            .set_timeout(Duration::from_secs(seconds.into()))
            .map_err(|e| e.to_string())?;
        let mut data = vec![0; 1024];
        match self.serial.read(&mut data) {
            Ok(n) if n > 0 => {
                data.truncate(n);
                Ok(data)
            }
            _ => Err("The keyboard stopped responding.".into()),
        }
    }
    pub(super) fn milliseconds(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.
    }
    pub(super) async fn pause(&self) {
        std::thread::sleep(Duration::from_millis(300));
    }
    pub(super) async fn close(self) {}
}

fn wait_for_port(usb: (u16, u16), timeout: Duration) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(path) = port(usb)? {
            return Ok(path);
        }
        if Instant::now() >= deadline {
            return Err("Keyboard not found. Check the USB cable and try again.".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub(super) async fn open(usb: (u16, u16), mode: Port) -> Result<Link, String> {
    let timeout = if matches!(mode, Port::Loader { automatic: true }) {
        Duration::from_secs(10)
    } else {
        Duration::ZERO
    };
    let path = wait_for_port(usb, timeout)?;
    if !timeout.is_zero() {
        // Permissions follow shortly after the port appears.
        std::thread::sleep(Duration::from_millis(500));
    }
    let mut serial = open_serial(&path)?;
    if matches!(mode, Port::Focus) {
        serial
            .write_data_terminal_ready(true)
            .map_err(|e| e.to_string())?;
    }
    Ok(Link {
        serial,
        start: Instant::now(),
    })
}

fn open_serial(path: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    serialport::new(path, 115_200)
        .timeout(Duration::from_secs(5))
        .open()
        .map_err(|e| format!("Cannot open {path}. Close other configurators. {e}"))
}

pub(super) async fn program(
    link: &mut Link,
    image: &Image,
    ops: Vec<Op>,
    progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    transfer(link.serial.as_mut(), image, ops, progress)
}

fn ask(
    link: &mut dyn serialport::SerialPort,
    text: &str,
    seconds: u8,
) -> Result<bool, &'static str> {
    link.write_all(text.as_bytes())
        .map_err(|_| "write failed")?;
    link.flush().map_err(|_| "write failed")?;
    let deadline = Instant::now() + Duration::from_secs(seconds.into());
    let mut frame = [0u8; 6];
    let mut used = 0;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || used == frame.len() {
            return Err("no reply");
        }
        link.set_timeout(left).map_err(|_| "port lost")?;
        match link.read(&mut frame[used..]) {
            Ok(0) | Err(_) => return Err("no reply"),
            Ok(count) => used += count,
        }
        match reply(&frame[..used]) {
            Some(Ok(acknowledged)) => return Ok(acknowledged),
            Some(Err(())) => return Err("unexpected reply"),
            None => {}
        }
    }
}

pub fn run(
    loader: (u16, u16),
    image: &Image,
    progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    let path = wait_for_port(loader, Duration::from_secs(15))?;
    std::thread::sleep(Duration::from_millis(500));
    transfer(open_serial(&path)?.as_mut(), image, script(image), progress)
}

fn transfer(
    link: &mut dyn serialport::SerialPort,
    image: &Image,
    ops: Vec<Op>,
    mut progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    let total = image.bytes().len();
    let mut done = 0;
    for op in ops {
        match op {
            Op::Ask {
                text,
                expect,
                seconds,
                stage,
            } => {
                progress(stage, done, total);
                match ask(link, &text, seconds) {
                    Ok(answer) if answer == expect => {}
                    // The keyboard restarts on a start request, which can swallow the reply.
                    Err(_) if stage == Stage::Start => {}
                    Ok(_) => return Err(refused(stage, "refused")),
                    Err(why) => return Err(refused(stage, why)),
                }
            }
            Op::Data(range) => {
                for part in image.bytes()[range.clone()].chunks(200) {
                    link.write_all(part)
                        .map_err(|_| refused(Stage::Write, "write failed"))?;
                }
                done = range.end;
            }
            Op::Settle => std::thread::sleep(Duration::from_millis(300)),
        }
    }
    Ok(())
}

#[test]
fn wired_scanners_require_one_wired_neuron() {
    let wired = wired_usb();
    assert_eq!(wired, (0x35ef, 0x0010));
    let port = (wired, "wired".into());
    assert_eq!(
        select_port(wired, std::slice::from_ref(&port)),
        Ok(Some("wired".into()))
    );
    for other in [(0x35ef, 0x0012), (0x35ef, 0x0020), (0x2e8a, 0x0003)] {
        let foreign = (other, "other".into());
        assert_eq!(select_port(wired, std::slice::from_ref(&foreign)), Ok(None));
        assert!(select_port(wired, &[port.clone(), foreign]).is_err());
    }
    assert!(select_port(wired, &[port, (wired, "second".into())]).is_err());
}

#[test]
fn macos_serial_aliases_count_as_one_device_but_two_loaders_are_ambiguous() {
    let id = (0x35ef, 0x0012);
    let mut ports = vec![
        (id, "/dev/tty.usbmodem1".into()),
        (id, "/dev/cu.usbmodem1".into()),
    ];
    assert_eq!(
        select_port(id, &ports),
        Ok(Some("/dev/cu.usbmodem1".into()))
    );
    assert_eq!(select_port((0x35ef, 0x0020), &ports), Ok(None));
    ports.push((id, "/dev/tty.usbmodem2".into()));
    assert!(select_port(id, &ports).is_err());
    ports.push((id, "/dev/cu.usbmodem2".into()));
    assert!(select_port(id, &ports).is_err());
}
