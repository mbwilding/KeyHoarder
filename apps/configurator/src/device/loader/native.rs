//! Desktop install: a thread finds the loader's serial port and runs the script on it.

use super::refused;
use crate::app::State;
use neuron_loader::{Image, Op, PRODUCT_ID, Stage, VENDOR_ID, reply, script};
use rune::AppHandle;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The loader's tty, found by its USB identity in sysfs.
fn port() -> Option<PathBuf> {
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
            ((id(usb, "idVendor")?, id(usb, "idProduct")?) == (VENDOR_ID, PRODUCT_ID))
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

fn run(image: &Image, mut progress: impl FnMut(Stage, usize, usize)) -> Result<(), String> {
    let found = Instant::now() + Duration::from_secs(15);
    let path = loop {
        match port() {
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

/// Installs on a worker thread, reports progress and reconnects the keyboard at the end.
pub fn install(image: Arc<Image>, handle: AppHandle<State>) {
    let spawned = std::thread::Builder::new().name("loader".into()).spawn({
        let handle = handle.clone();
        move || {
            let report = handle.clone();
            let result = run(&image, move |stage, done, total| {
                report.update(move |s, _| s.flash_progress(stage, done, total));
            });
            let ok = result.is_ok();
            handle.update(move |s, _| s.flashed(result, false));
            if !ok {
                return;
            }
            // The application needs a moment to enumerate before it can be opened.
            for _ in 0..10 {
                std::thread::sleep(Duration::from_secs(1));
                let board = &keyboards::DYGMA_DEFY;
                let id = Some((board.usb_vendor, board.usb_product));
                let found = crate::device::native::scan().unwrap_or_default();
                if let Some(found) = found.into_iter().find(|f| f.id == id) {
                    std::thread::sleep(Duration::from_millis(500));
                    handle.update(move |s, _| s.connect_to(&found));
                    return;
                }
            }
            handle.update(|s, _| {
                s.fail_flash(
                    "The image was installed and started, but the keyboard did not come back.",
                )
            });
        }
    });
    if spawned.is_err() {
        handle.update(|s, _| s.fail_flash("No thread for the install. Nothing was erased."));
    }
}
