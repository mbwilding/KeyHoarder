//! Desktop install: a thread finds the loader's serial port and runs the script on it.

use super::refused;
use neuron_loader::{Image, Op, Stage, reply, script};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The loader's tty, found by its USB identity in sysfs.
fn port(loader: (u16, u16)) -> Option<PathBuf> {
    let id = |device: &std::path::Path, name: &str| {
        let text = std::fs::read_to_string(device.join(name)).ok()?;
        u16::from_str_radix(text.trim(), 16).ok()
    };
    std::fs::read_dir("/sys/class/tty")
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("ttyACM"))
        .find_map(|entry| {
            let usb = std::fs::canonicalize(entry.path().join("device")).ok()?;
            let usb = usb.parent()?;
            ((id(usb, "idVendor")?, id(usb, "idProduct")?) == loader)
                .then(|| PathBuf::from("/dev").join(entry.file_name()))
        })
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
    mut progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    let found = Instant::now() + Duration::from_secs(15);
    let path = loop {
        match port(loader) {
            Some(path) => break path,
            None if Instant::now() > found => {
                return Err("The loader's serial port did not appear. Nothing was erased.".into());
            }
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    std::thread::sleep(Duration::from_millis(500));
    let mut link = serialport::new(path.to_string_lossy(), 115_200)
        .timeout(Duration::from_secs(2))
        .open()
        .map_err(|e| format!("{}: {e}. Nothing was erased.", path.display()))?;
    let total = image.bytes().len();
    let mut done = 0;
    for op in script(image) {
        match op {
            Op::Ask {
                text,
                expect,
                seconds,
                stage,
            } => {
                progress(stage, done, total);
                match ask(link.as_mut(), &text, seconds) {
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
