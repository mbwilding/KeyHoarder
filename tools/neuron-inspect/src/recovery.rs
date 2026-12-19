#![forbid(unsafe_code)]

#[path = "recovery/history.rs"]
mod history;
#[path = "recovery/identity.rs"]
mod identity;
#[path = "recovery/replay.rs"]
mod replay;

use neuron_inspect::{APP, RF, Result, build_image};
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const USAGE: &str = "cargo check-recovery --identify
cargo check-recovery --compare-exports <first.json> <second.json>
cargo check-recovery --replay <export.json> [--over <previous.json>] [--repeat-cuts]
cargo check-recovery --replay-template <template.json> [--over <previous.json>] [--repeat-cuts]
cargo check-recovery --history <export.json> < journal.jsonl
cargo check-recovery <release.hex> <radio.hex> <export.json> <private-copy.json> [--watch <seconds>]";
const DEVICE: &[u8] = include_bytes!("../../../fixtures/defy-usb/descriptors.bin");
const HID: &[u8] = include_bytes!("../../../fixtures/defy-usb/report_descriptor.bin");
const HELP: &str = include_str!("../../../fixtures/defy-usb/focus-help.txt");

fn release_evidence(app: &[u8]) -> Result<()> {
    let offset = 0x50048 - APP;
    let mut device = <[u8; 18]>::try_from(
        app.get(offset..offset + 18)
            .ok_or("missing TinyUSB device template")?,
    )?;
    if device[4..7] != [0; 3] {
        return Err("unexpected initial USB class".into());
    }
    device[4..7].copy_from_slice(&[0xef, 2, 1]);
    if device != DEVICE[..18] {
        return Err("TinyUSB device template differs from application capture".into());
    }
    let mut count = 0;
    for group in HELP.trim_end().split("\n\n") {
        let text = format!("{group}\0");
        if !app.windows(text.len()).any(|w| w == text.as_bytes()) {
            return Err("missing captured Focus help group in application".into());
        }
        count += group.lines().count();
    }
    println!("Pinned application matches the USB device template and {count} cached Focus names.");
    Ok(())
}

fn backup(data: &[u8], serial: &str) -> Result<()> {
    let json: Value = serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?;
    if serial.is_empty()
        || !json["neuronID"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(serial))
    {
        return Err("backup identity differs from connected application".into());
    }
    let count = replay::validated_export(json)?.len();
    println!(
        "Backup matches the USB identity. Verified {count} numeric settings in RAM. Pairing excluded."
    );
    Ok(())
}

fn bazecor_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

fn checked_entries(json: &Value, format: replay::Format) -> Result<Vec<(&str, &str)>> {
    let mut entries = HashMap::new();
    let mut ordered = Vec::new();
    for item in json["backup"].as_array().ok_or("missing command list")? {
        let name = item["command"].as_str().ok_or("missing command name")?;
        let value = bazecor_trim(item["data"].as_str().ok_or("missing command data")?);
        if name.is_empty() || entries.insert(name, value).is_some() {
            return Err("empty or duplicate backup command".into());
        }
        ordered.push((name, value));
    }
    for (name, count) in [
        ("keymap.custom", 800),
        ("macros.map", 2048),
        ("superkeys.map", 774),
        ("palette", 64),
        ("colormap.map", 1780),
        ("settings.defaultLayer", 1),
    ] {
        let mut fields = entries
            .get(name)
            .ok_or_else(|| format!("missing {name}"))?
            .split_whitespace();
        let n = fields.clone().count();
        let partial = format == replay::Format::Template
            && matches!(name, "macros.map" | "superkeys.map")
            && (1..count).contains(&n);
        if (n != count && !partial) || !fields.all(|v| v.parse::<u16>().is_ok()) {
            return Err(format!("unexpected {name} format for the captured Defy export").into());
        }
    }
    Ok(ordered)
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
            "00" => cdc = identity::acm(&iface)?,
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
    let mut waiting_for_acm = false;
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
        if mode == Mode::Bootloader {
            let bound = identity::bound(port)?;
            if !bound {
                if !waiting_for_acm {
                    identity::describe(port, mode)?;
                }
                waiting_for_acm = true;
                continue;
            }
            let historical = identity::describe(port, mode)?;
            if port.join("serial").try_exists()? {
                let current = attribute(port, "serial")?;
                if historical && current == identity::N2_PLACEHOLDER {
                    println!("Historical N2 placeholder serial. Port correlation only.");
                } else if current.eq_ignore_ascii_case(serial) {
                    println!("Bootloader serial matches the application.");
                } else {
                    return Err("cannot correlate different USB serials across modes".into());
                }
            } else {
                println!("No bootloader serial available. Port correlation only.");
            }
        } else if mode == Mode::Application {
            let Ok(current) = application(port) else {
                continue;
            };
            if current != serial {
                return Err("application identity changed".into());
            }
        }
        println!("{} ms: {mode:?}", started.elapsed().as_millis());
        last = mode;
        waiting_for_acm = false;
        saw_boot |= mode == Mode::Bootloader;
        if saw_boot && mode == Mode::Application {
            println!(
                "Observed a same-port USB cycle only. No proof of bootloader build, flash or settings restoration."
            );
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
    if args.first().is_some_and(|arg| arg == "--compare-exports") {
        let [_, first, second] = args.as_slice() else {
            return Err(USAGE.into());
        };
        return replay::compare(&fs::read(first)?, &fs::read(second)?);
    }
    if let Some(format) = args.first().and_then(|arg| match arg.to_str()? {
        "--replay" => Some(replay::Format::Export),
        "--replay-template" => Some(replay::Format::Template),
        _ => None,
    }) {
        let (args, repeat) = match args.as_slice() {
            [args @ .., flag] if flag == "--repeat-cuts" => (args, true),
            args => (args, false),
        };
        let previous = match args {
            [_, _] => None,
            [_, _, flag, path] if flag == "--over" => Some(fs::read(path)?),
            _ => return Err(USAGE.into()),
        };
        return replay::run(&fs::read(&args[1])?, previous.as_deref(), repeat, format);
    }
    let root = Path::new("/sys/bus/usb/devices");
    if args.len() == 1 && args[0] == "--identify" {
        return identity::identify(root);
    }
    if args.len() == 2 && args[0] == "--history" {
        let json: Value =
            serde_json::from_slice(&fs::read(&args[1])?).map_err(|_| "invalid backup JSON")?;
        let id = json["neuronID"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("missing backup identity")?;
        return history::audit(std::io::stdin().lock(), id);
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
    let stock = build_image(
        &fs::read_to_string(release)?,
        &fs::read_to_string(rf)?,
        None,
    )?;
    release_evidence(&stock[APP - RF..])?;
    let data = copies(original.as_ref(), copy.as_ref())?;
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
    fn application_evidence_requires_template_and_complete_help_groups() {
        let mut app = vec![0; 0x50048 - APP];
        let base = app.len();
        app.extend_from_slice(&DEVICE[..18]);
        app[base + 4..base + 7].fill(0);
        for group in HELP.trim_end().split("\n\n") {
            app.extend_from_slice(group.as_bytes());
            app.push(0);
        }
        assert_eq!(
            HELP.split_whitespace()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            89
        );
        assert!(release_evidence(&app).is_ok());
        app[base + 10] = 0x13;
        assert!(release_evidence(&app).is_err());
        app[base + 10] = 0x12;
        app.pop();
        assert!(release_evidence(&app).is_err());
        assert!(release_evidence(&[]).is_err());
    }

    #[test]
    fn checks_identity_and_rejects_duplicate_or_truncated_backup_fields() {
        let mut data = json!({"neuronID":"abc","backup":[
            {"command":"keymap.custom","data":"0 ".repeat(800)},
            {"command":"settings.defaultLayer","data":"0"},
            {"command":"macros.map","data":"1 ".repeat(2048)},
            {"command":"superkeys.map","data":"1 ".repeat(774)},
            {"command":"palette","data":"3 ".repeat(64)},
            {"command":"colormap.map","data":"4 ".repeat(1780)}
        ]});
        let check = |v: &Value, id: &str| backup(v.to_string().as_bytes(), id);
        assert!(check(&data, "ABC").is_ok());
        assert!(check(&data, "other").is_err());
        data["backup"][0]["data"] = json!("0 ".repeat(799));
        assert!(check(&data, "abc").is_err());
        data["backup"][0]["data"] = json!("0 ".repeat(800));
        for (i, count) in [(0, 800), (2, 2048), (3, 774), (4, 64), (5, 1780)] {
            for n in [1, count - 1, count + 1] {
                let mut truncated = data.clone();
                truncated["backup"][i]["data"] = json!("1 ".repeat(n));
                assert!(check(&truncated, "abc").is_err(), "index {i} length {n}");
            }
        }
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
        fs::write(cdc.join("bInterfaceClass"), "02")?;
        fs::write(cdc.join("bInterfaceSubClass"), "02")?;
        fs::write(hid.join("bInterfaceNumber"), "02")?;
        fs::write(hid.join("hid/report_descriptor"), HID)?;
        fs::write(port.join("idVendor"), "35ef")?;
        fs::write(port.join("serial"), "synthetic")?;
        fs::write(port.join("descriptors"), DEVICE)?;
        let mut boot = DEVICE.to_vec();
        boot[10] = 0x13;
        let replay = |sequence: &[(&str, &[u8], &str)]| {
            let mut steps = sequence.iter();
            watch(&root, &port, "synthetic", || {
                let Some((pid, descriptors, serial)) = steps.next() else {
                    return false;
                };
                fs::write(port.join("idProduct"), pid).unwrap();
                fs::write(port.join("serial"), serial).unwrap();
                fs::write(port.join("descriptors"), descriptors).unwrap();
                true
            })
        };
        let app = ("0012", DEVICE, "synthetic");
        let absent = ("0000", DEVICE, "synthetic");
        let loader = ("0013", boot.as_slice(), "synthetic");
        assert!(replay(&[app, absent, app]).is_err());
        assert!(replay(&[loader]).is_err());
        identity::identify(&root)?;
        replay(&[absent, loader, absent, app])?;
        identity::identify(&root)?;
        let mut historical = boot.clone();
        historical[..18].copy_from_slice(&neuron_inspect::bootloader::N2_USB);
        let placeholder = identity::N2_PLACEHOLDER;
        let observed = include_bytes!("../../../fixtures/defy-usb/bootloader-descriptors.bin");
        replay(&[absent, ("0013", observed, placeholder), absent, app])?;
        assert!(replay(&[("0013", &boot, placeholder), app]).is_err());
        assert!(replay(&[("0013", &historical, "different"), app]).is_err());
        assert!(
            replay(&[
                ("0013", &historical, placeholder),
                ("0012", DEVICE, "different")
            ])
            .is_err()
        );
        replay(&[("0013", &historical, placeholder), app])?;
        assert!(replay(&[("0013", DEVICE, "synthetic"), app]).is_err());
        assert!(replay(&[("0013", &boot, "different"), app]).is_err());
        assert!(replay(&[loader, ("0012", DEVICE, "different")]).is_err());
        assert!(replay(&[loader, ("0012", &[0], "synthetic")]).is_err());
        fs::write(cdc.join("bInterfaceSubClass"), "01")?;
        assert!(replay(&[loader]).is_err());
        assert!(identity::identify(&root).is_err());
        let mut steps = 0;
        watch(&root, &port, "synthetic", || {
            steps += 1;
            match steps {
                1 => fs::remove_file(port.join("serial")).unwrap(),
                2 => fs::write(cdc.join("bInterfaceSubClass"), "02").unwrap(),
                3 => {
                    fs::write(port.join("idProduct"), "0012").unwrap();
                    fs::write(port.join("serial"), "synthetic").unwrap();
                    fs::write(port.join("descriptors"), DEVICE).unwrap();
                }
                _ => return false,
            }
            true
        })?;
        let other = root.join("1-3");
        fs::create_dir(&other)?;
        fs::write(other.join("idVendor"), "35ef")?;
        fs::write(other.join("idProduct"), "0013")?;
        assert!(identity::identify(&root).is_err());
        fs::remove_dir_all(other)?;
        fs::rename(&port, root.join("1-3"))?;
        let mut polls = std::iter::once(());
        let err = watch(&root, &port, "synthetic", || polls.next().is_some()).unwrap_err();
        assert!(err.to_string().contains("different USB path"));
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
