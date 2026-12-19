use super::{
    Link, Result, USAGE,
    enumeration::{Profile, Watch},
    focus::{self, setting},
    transport,
};
use defy_core::focus::image;
use neuron_inspect::replay;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    time::Duration,
};

type Settings = Vec<(&'static str, Vec<u16>)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Backup,
    Restore,
    Verify,
    FirstSave,
}

fn parse(args: &[OsString]) -> Result<(Mode, &Path, Option<&str>)> {
    let [flag, file, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let mode = match flag.to_str() {
        Some("--backup") => Mode::Backup,
        Some("--restore") => Mode::Restore,
        Some("--verify-backup") => Mode::Verify,
        Some("--first-save") => Mode::FirstSave,
        _ => return Err(USAGE.into()),
    };
    if file.is_empty() || file.to_string_lossy().starts_with('-') {
        return Err(USAGE.into());
    }
    let path = match rest {
        [] => None,
        [p, port, tail @ ..] if p == "--port" => {
            match (mode, tail) {
                (Mode::Restore, [ack]) if ack == "--confirm-restore" => (),
                (Mode::FirstSave, [ack]) if ack == "--confirm-first-save" => (),
                (Mode::Backup | Mode::Verify, []) => (),
                _ => return Err(USAGE.into()),
            }
            let path = port.to_str().ok_or(USAGE)?;
            if path.is_empty() || path.starts_with('-') {
                return Err(USAGE.into());
            }
            Some(path)
        }
        _ => return Err(USAGE.into()),
    };
    Ok((mode, Path::new(file), path))
}

fn count(name: &str) -> usize {
    match name {
        "keymap.custom" => 800,
        "macros.map" => 2048,
        "superkeys.map" => 774,
        "palette" => 64,
        "colormap.map" => 1780,
        "combos.map" => 289,
        _ => 1,
    }
}

fn ordered() -> impl Iterator<Item = &'static str> {
    std::iter::once("superkeys.map")
        .chain(image::backup_commands().filter(|n| *n != "superkeys.map"))
}

fn validate(json: Value) -> Result<(String, Settings)> {
    let id = json["neuronID"]
        .as_str()
        .filter(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("missing or invalid Defy identity")?
        .to_owned();
    let device = &json["neuron"]["device"];
    if device["info"]["product"] != "Defy"
        || device["info"]["keyboardType"] != "wireless"
        || device["usb"]["vendorId"] != dygma_device::defy::usb::VENDOR
        || device["usb"]["productId"] != 0x12
        || json["neuron"]["id"]
            .as_str()
            .is_some_and(|n| !n.is_empty() && !n.eq_ignore_ascii_case(&id))
    {
        return Err("conflicting or unsupported Defy metadata".into());
    }
    let mut settings = replay::validated_export(json)?;
    let mut result = Vec::new();
    let legacy = settings.len() == 35;
    for name in ordered() {
        let Some((values, _)) = settings.remove(name) else {
            if legacy
                && ["combos.", "capsword.", "autoshift."]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
            {
                continue;
            }
            return Err(format!("missing {name}").into());
        };
        if values.len() != count(name) {
            return Err(format!("wrong field count for {name}").into());
        }
        result.push((name, values));
    }
    Ok((id, result))
}

fn text(values: &[u16]) -> String {
    values
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn export(id: &str, profile: Profile, settings: &Settings) -> Value {
    let rows: Vec<_> = settings
        .iter()
        .map(|(command, values)| json!({"command":command,"data":text(values)}))
        .collect();
    let version = match profile {
        Profile::Stock => "v2.6.0",
        Profile::Embassy => focus::RUST_VERSION,
    };
    json!({
        "neuronID":id,
        "neuron":{"id":id,"name":"Defy","layers":[],"macros":[],"superkeys":[],
            "device":{"info":{"vendor":"Dygma","product":"Defy","keyboardType":"wireless","displayName":"Dygma Defy Wireless","urls":[]},
                "usb":{"vendorId":0x35ef,"productId":0x0012}}},
        "versions":{"bazecor":version},
        "backup":rows
    })
}

fn save(path: &Path, json: &Value) -> Result<()> {
    let data = serde_json::to_vec_pretty(json)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(&data)?;
    file.sync_all()?;
    if fs::read(path)? != data {
        return Err("saved export differs".into());
    }
    Ok(())
}

fn read(port: &mut (impl Link + ?Sized), name: &str) -> Result<Vec<u16>> {
    let reply = setting(port, name, None)?;
    let fields = reply
        .split(' ')
        .map(|s| s.parse::<u16>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| format!("invalid numeric response for {name}"))?;
    if fields.len() != count(name) {
        return Err(format!("incomplete reply for {name}").into());
    }
    Ok(fields)
}

fn capture(port: &mut (impl Link + ?Sized)) -> Result<Settings> {
    ordered()
        .map(|name| Ok((name, read(port, name)?)))
        .collect()
}

fn verify(port: &mut (impl Link + ?Sized), expected: &Settings, mode_zero: bool) -> Result<()> {
    let mut changed = Vec::new();
    for (name, values) in expected {
        if read(port, name)? != *values {
            changed.push(*name);
        }
    }
    if mode_zero && read(port, "led.mode")? != [0] {
        changed.push("led.mode")
    }
    if !changed.is_empty() {
        return Err(format!("direct readback differs for {}", changed.join(", ")).into());
    }
    Ok(())
}

fn write(port: &mut (impl Link + ?Sized), name: &str, data: &str) -> Result<()> {
    if !setting(port, name, Some(data))?.is_empty() {
        return Err(format!("unexpected acknowledgement for {name}").into());
    }
    port.settle();
    Ok(())
}

fn restore(
    port: &mut (impl Link + ?Sized),
    profile: Profile,
    expected: &Settings,
) -> Result<Settings> {
    let mut after = capture(port)?;
    let mut remap = false;
    for (name, values) in expected {
        let (_, prior) = after
            .iter_mut()
            .find(|(n, _)| n == name)
            .ok_or("missing live field")?;
        if values == prior && !(remap && matches!(*name, "keymap.custom" | "keymap.onlyCustom")) {
            continue;
        }
        remap |= matches!(*name, "superkeys.map" | "keymap.custom");
        let data = if profile == Profile::Stock
            && values[0] > 255
            && matches!(
                *name,
                "qukeys.holdTimeout" | "mouse.speedDelay" | "mouse.accelDelay" | "mouse.wheelDelay"
            ) {
            let [lo, hi] = values[0].to_le_bytes();
            format!("{lo} {hi}")
        } else {
            text(values)
        };
        write(port, name, &data)?;
        prior.clone_from(values);
    }
    write(port, "led.mode", "0")?;
    Ok(after)
}

fn restore_checked<P: std::ops::DerefMut>(
    mut port: P,
    profile: Profile,
    expected: &Settings,
    reconnect: impl FnOnce(P) -> Result<P>,
) -> Result<usize>
where
    P::Target: Link,
{
    let after = restore(&mut *port, profile, expected)?;
    let mut fresh = reconnect(port)?;
    verify(&mut *fresh, &after, true)?;
    Ok(after.len() - expected.len())
}

fn snapshot(port: &mut (impl Link + ?Sized), id: &str, profile: Profile) -> Result<Value> {
    let settings = capture(port)?;
    let json = export(id, profile, &settings);
    if validate(json.clone())?.1 != settings {
        return Err("backup conversion changed values".into());
    }
    verify(port, &settings, false)?;
    Ok(json)
}

fn check_identity(source: &str, id: &str) -> Result<()> {
    if !id.eq_ignore_ascii_case(source) {
        return Err("backup identity differs from application".into());
    }
    Ok(())
}

fn first_save(port: &mut (impl Link + ?Sized), expected: &Settings) -> Result<()> {
    if expected.len() != image::backup_commands().count()
        || setting(port, "hardware.settingsPages", None)? != "1 0x77000 blank blank"
        || setting(port, "settings.save", None)? != "ready"
    {
        return Err(
            "expected a complete backup, two blank upper pages and a ready first save".into(),
        );
    }
    verify(port, expected, true)?;
    if setting(port, "settings.save confirm", None)? != "pending"
        || setting(port, "settings.save", None)? != "verified"
    {
        return Err("first save unverified, do not retry automatically".into());
    }
    verify(port, expected, true)
}

pub fn run(args: &[OsString]) -> Result<()> {
    let (mode, file, path) = parse(args)?;
    let input = if mode == Mode::Backup {
        if file.try_exists()? {
            return Err("backup destination exists".into());
        }
        None
    } else {
        let result =
            validate(serde_json::from_slice(&fs::read(file)?).map_err(|_| "invalid backup JSON")?)?;
        if mode == Mode::FirstSave && result.1.len() != image::backup_commands().count() {
            return Err("first save requires a complete backup".into());
        }
        println!(
            "Validated {} settings in RAM. Pairing excluded.",
            result.1.len()
        );
        Some(result)
    };
    let Some(path) = path else {
        println!("Offline {mode:?} preview. No device access or file writes.");
        return Ok(());
    };
    let (profile, watch) = [Profile::Stock, Profile::Embassy]
        .into_iter()
        .find_map(|p| Watch::application(path, p).ok().map(|w| (p, w)))
        .ok_or("unrecognised Defy application or USB interface")?;
    if mode == Mode::FirstSave && profile != Profile::Embassy {
        return Err("first save requires Rust firmware".into());
    }
    let id = watch.serial()?;
    if let Some((source, _)) = &input {
        check_identity(source, id)?;
    }
    let open = || -> Result<_> {
        let mut port = transport::application(path)?;
        if Watch::application(path, profile)? != watch {
            return Err("application identity changed".into());
        }
        port.settle();
        focus::identify(port.as_mut(), profile)?;
        Ok(port)
    };
    let mut port = open()?;
    match (mode, input) {
        (Mode::FirstSave, Some((_, settings))) => {
            first_save(port.as_mut(), &settings)?;
            println!(
                "Firmware verified both pages. Live settings matched. Cold boot still untested."
            );
        }
        (Mode::Backup, None) => {
            let json = snapshot(port.as_mut(), id, profile)?;
            save(file, &json)?;
            println!(
                "Saved and verified {} settings. Pairing and desktop names excluded.",
                image::backup_commands().count()
            );
        }
        (Mode::Restore, Some((_, settings))) => {
            let retained = restore_checked(port, profile, &settings, |port| {
                drop(port);
                std::thread::sleep(Duration::from_secs(4));
                open()
            })
            .map_err(|e| format!("Restore unverified. Settings may be partially applied. {e}"))?;
            println!(
                "Verified {} supplied settings, {} retained settings and lighting mode zero on a fresh connection. Cold persistence untested.",
                settings.len(),
                retained
            );
        }
        (Mode::Verify, Some((_, settings))) => {
            verify(port.as_mut(), &settings, false)?;
            println!(
                "All {} supplied settings match direct readback.",
                settings.len()
            );
        }
        _ => unreachable!(),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
