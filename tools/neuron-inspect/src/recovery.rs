#![forbid(unsafe_code)]

use neuron_inspect::{Result, build_image};
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const USAGE: &str = "cargo check-recovery <release.hex> <radio.hex> <export.json> <private-copy.json> [--watch <seconds>]";
const DEVICE: &[u8] = include_bytes!("../../../fixtures/defy-usb/descriptors.bin");
const HID: &[u8] = include_bytes!("../../../fixtures/defy-usb/report_descriptor.bin");

fn backup(data: &[u8], serial: &str) -> Result<()> {
    let json: Value = serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?;
    if serial.is_empty()
        || !json["neuronID"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(serial))
    {
        return Err("backup identity differs from connected application".into());
    }
    let mut entries = HashMap::new();
    for item in json["backup"].as_array().ok_or("missing command list")? {
        let name = item["command"].as_str().ok_or("missing command name")?;
        let value = item["data"].as_str().ok_or("missing command data")?;
        if name.is_empty() || entries.insert(name, value).is_some() {
            return Err("empty or duplicate backup command".into());
        }
    }
    for (name, count) in [
        ("keymap.custom", 800),
        ("macros.map", 2048),
        ("palette", 64),
        ("colormap.map", 1780),
        ("settings.defaultLayer", 1),
    ] {
        let mut fields = entries
            .get(name)
            .ok_or_else(|| format!("missing {name}"))?
            .split_whitespace();
        if fields.clone().count() != count || !fields.all(|v| v.parse::<u16>().is_ok()) {
            return Err(format!("unexpected {name} format for the captured Defy export").into());
        }
    }
    if !entries
        .get("superkeys.map")
        .is_some_and(|v| !v.trim().is_empty())
    {
        return Err("missing superkeys data".into());
    }
    println!(
        "Backup matches the USB identity. Checked {} distinct entries and key data dimensions.",
        entries.len()
    );
    Ok(())
}

fn copies(original: &Path, copy: &Path) -> Result<Vec<u8>> {
    let (a, b) = (fs::metadata(original)?, fs::metadata(copy)?);
    if !a.is_file() || !b.is_file() {
        return Err("expected two regular backup files".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if a.dev() == b.dev() && a.ino() == b.ino() {
            return Err("backup points to the original file".into());
        }
        if b.mode() & 0o077 != 0 {
            return Err("private copy permits group or other access".into());
        }
    }
    let data = fs::read(original)?;
    if data != fs::read(copy)? {
        return Err("backup files differ".into());
    }
    Ok(data)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Absent,
    Application,
    Bootloader,
}

fn attribute(dir: &Path, name: &str) -> Result<String> {
    Ok(fs::read_to_string(dir.join(name))?.trim().to_owned())
}

fn detect(root: &Path) -> Result<Option<(PathBuf, Mode)>> {
    let mut found = None;
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.join("idVendor").is_file() && attribute(&path, "idVendor")? == "35ef" {
            let mode = match attribute(&path, "idProduct")?.as_str() {
                "0012" => Mode::Application,
                "0013" => Mode::Bootloader,
                _ => continue,
            };
            if found.replace((path, mode)).is_some() {
                return Err("ambiguous Neuron USB devices".into());
            }
        }
    }
    Ok(found)
}

fn application(dir: &Path) -> Result<String> {
    if fs::read(dir.join("descriptors"))? != DEVICE {
        return Err("USB descriptors differ from the stock capture".into());
    }
    let mut hid = false;
    let mut cdc = false;
    for entry in fs::read_dir(dir)? {
        let iface = entry?.path();
        if !iface.join("bInterfaceNumber").is_file() {
            continue;
        }
        match attribute(&iface, "bInterfaceNumber")?.as_str() {
            "00" => {
                cdc = fs::read_dir(iface.join("tty"))?
                    .any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("ttyACM")))
            }
            "02" => {
                for node in fs::read_dir(iface)? {
                    let report = node?.path().join("report_descriptor");
                    if report.is_file() && fs::read(report)? == HID {
                        hid = true;
                    }
                }
            }
            _ => {}
        }
    }
    if !hid || !cdc {
        return Err("missing stock HID descriptor or CDC ACM binding".into());
    }
    attribute(dir, "serial")
}

fn watch(root: &Path, port: &Path, serial: &str, mut poll: impl FnMut() -> bool) -> Result<()> {
    let started = Instant::now();
    let mut last = Mode::Application;
    let mut saw_boot = false;
    while poll() {
        let mode = match detect(root) {
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(e) => return Err(e),
            Ok(Some((path, mode))) if path == port => mode,
            Ok(Some(_)) => return Err("Neuron appeared on a different USB path".into()),
            Ok(None) => Mode::Absent,
        };
        if mode == last {
            continue;
        }
        if mode == Mode::Application {
            let Ok(current) = application(port) else {
                continue;
            };
            if current != serial {
                return Err("application identity changed".into());
            }
        }
        println!("{} ms: {mode:?}", started.elapsed().as_millis());
        last = mode;
        saw_boot |= mode == Mode::Bootloader;
        if saw_boot && mode == Mode::Application {
            println!("Observed USB mode cycle only. No proof of flash or settings restoration.");
            return Ok(());
        }
    }
    Err("no complete application to bootloader to application cycle observed".into())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("{USAGE}");
        return Ok(());
    }
    let [release, rf, original, copy, tail @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let timeout = match tail {
        [] => None,
        [flag, secs] if flag == "--watch" => Some(Duration::from_secs(
            secs.to_str().ok_or(USAGE)?.parse::<u64>()?,
        )),
        _ => return Err(USAGE.into()),
    };
    build_image(
        &fs::read_to_string(release)?,
        &fs::read_to_string(rf)?,
        None,
    )?;
    let data = copies(original.as_ref(), copy.as_ref())?;
    let root = Path::new("/sys/bus/usb/devices");
    let Some((port, Mode::Application)) = detect(root)? else {
        return Err("expected one running Defy Wireless application on Linux".into());
    };
    let serial = application(&port)?;
    println!("Application 35ef:0012, stock USB and HID descriptors and CDC binding confirmed.");
    backup(&data, &serial)?;
    println!("Private copy matches. Bootloader entry, writes and restoration remain unverified.");
    if let Some(duration) = timeout {
        let started = Instant::now();
        watch(root, &port, &serial, || {
            std::thread::sleep(Duration::from_millis(100));
            started.elapsed() < duration
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checks_identity_and_rejects_duplicate_or_truncated_backup_fields() {
        let mut data = json!({"neuronID":"abc","backup":[
            {"command":"keymap.custom","data":"0 ".repeat(800)},
            {"command":"settings.defaultLayer","data":"0"},
            {"command":"macros.map","data":"1 ".repeat(2048)},
            {"command":"superkeys.map","data":"2"},
            {"command":"palette","data":"3 ".repeat(64)},
            {"command":"colormap.map","data":"4 ".repeat(1780)}
        ]});
        let check = |v: &Value, id: &str| backup(v.to_string().as_bytes(), id);
        assert!(check(&data, "ABC").is_ok());
        assert!(check(&data, "other").is_err());
        data["backup"][0]["data"] = json!("0 ".repeat(799));
        assert!(check(&data, "abc").is_err());
        data["backup"][0]["data"] = json!("0 ".repeat(800));
        let duplicate = data["backup"][1].clone();
        data["backup"].as_array_mut().unwrap().push(duplicate);
        assert!(check(&data, "abc").is_err());
    }

    #[test]
    fn recognises_only_a_complete_usb_cycle_at_the_same_port() -> Result<()> {
        let root = env::temp_dir().join(format!("neuron-test-{}", std::process::id()));
        fs::create_dir(&root)?;
        let port = root.join("1-2");
        let cdc = port.join("1-2:1.0");
        let hid = port.join("1-2:1.2");
        fs::create_dir_all(cdc.join("tty/ttyACM1"))?;
        fs::create_dir_all(hid.join("hid"))?;
        fs::write(cdc.join("bInterfaceNumber"), "00")?;
        fs::write(hid.join("bInterfaceNumber"), "02")?;
        fs::write(hid.join("hid/report_descriptor"), HID)?;
        fs::write(port.join("idVendor"), "35ef")?;
        fs::write(port.join("serial"), "synthetic")?;
        fs::write(port.join("descriptors"), DEVICE)?;
        let replay = |sequence: &[&str]| {
            let mut steps = sequence.iter();
            watch(&root, &port, "synthetic", || {
                let Some(pid) = steps.next() else {
                    return false;
                };
                fs::write(port.join("idProduct"), pid).unwrap();
                true
            })
        };
        assert!(replay(&["0012", "0000", "0012"]).is_err());
        assert!(replay(&["0013"]).is_err());
        replay(&["0000", "0013", "0000", "0012"])?;
        fs::write(port.join("serial"), "different")?;
        assert!(replay(&["0013", "0012"]).is_err());
        fs::write(port.join("serial"), "synthetic")?;
        fs::write(port.join("descriptors"), [0])?;
        assert!(replay(&["0013", "0012"]).is_err());
        fs::rename(&port, root.join("1-3"))?;
        let mut polls = std::iter::once(());
        let err = watch(&root, &port, "synthetic", || polls.next().is_some()).unwrap_err();
        assert!(err.to_string().contains("different USB path"));
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
