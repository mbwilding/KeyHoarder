//! Settings and loader entry over the HID configuration interface. Backups are the same versioned
//! record the firmware stores, built on the host through the typed model.

use config_client::{
    Client, Transport,
    hidraw::{self, Hidraw},
    model::{read_model, record, write_model},
};
use config_protocol::{LoaderState, LoaderStep, SaveState};
use keyboard_settings::{LAYER_NAMES_COUNT, Model};
use neuron_inspect::Result;
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

pub const USAGE: &str = "cargo flash-neuron --identify [--device <hidraw>]
cargo flash-neuron --half-loaders [--device <hidraw>]
cargo flash-neuron --backup <output.record> [--device <hidraw>]
cargo flash-neuron --restore <input.record> [--device <hidraw> --confirm-restore]
cargo flash-neuron --save [--device <hidraw> --confirm-save]
cargo flash-neuron --enter-bootloader [--device <hidraw> --confirm-request-page]
HID modes list matching devices without --device. Restore writes live settings without saving.";

fn private_file(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn open(device: &str) -> Result<Client<Hidraw>> {
    let path = Path::new(device);
    if !path.starts_with("/dev") || !hidraw::devices()?.iter().any(|d| d == path) {
        return Err(format!("{device} is not a configuration interface").into());
    }
    Ok(Client::new(Hidraw::open(path)?))
}

fn list() -> Result<()> {
    let devices = hidraw::devices()?;
    if devices.is_empty() {
        println!(
            "No configuration interface found. Rust builds with HID configuration expose one."
        );
    }
    for device in devices {
        println!("{}", device.display());
    }
    Ok(())
}

fn summary(model: &Model) {
    let keys = (0..800)
        .filter(|&i| model.key(i).is_some_and(|k| k != 0))
        .count();
    let names: Vec<&str> = (0..LAYER_NAMES_COUNT)
        .filter_map(|l| model.layer_name(l))
        .filter(|n| !n.is_empty())
        .collect();
    println!(
        "{keys} mapped keys, LED mode {}, named layers {names:?}",
        model.mode()
    );
}

fn enter<T: Transport>(client: &mut Client<T>) -> Result<()> {
    match client.loader(LoaderStep::Arm)? {
        LoaderState::Waiting => {}
        state => return Err(format!("loader entry not armed: {state:?}").into()),
    }
    println!("{}", crate::confirmation_prompt());
    let deadline = Instant::now() + crate::KEY_WINDOW;
    while Instant::now() < deadline {
        match client.loader(LoaderStep::Status)? {
            LoaderState::Confirmed => {
                let state = client.loader(LoaderStep::Confirm)?;
                println!("Loader entry: {state:?}");
                return if state == LoaderState::Entering {
                    Ok(())
                } else {
                    Err("the keyboard did not enter the loader".into())
                };
            }
            LoaderState::Waiting => std::thread::sleep(Duration::from_millis(100)),
            state => return Err(format!("loader entry stopped: {state:?}").into()),
        }
    }
    Err("no key press within 30 seconds".into())
}

pub fn run(args: &[OsString]) -> Result<()> {
    let args: Vec<&str> = args
        .iter()
        .map(|a| a.to_str().ok_or(USAGE))
        .collect::<std::result::Result<_, _>>()?;
    match args.as_slice() {
        ["--identify"]
        | ["--half-loaders"]
        | ["--backup", _]
        | ["--save"]
        | ["--enter-bootloader"] => list(),
        ["--half-loaders", "--device", device] => half_loaders(&mut open(device)?),
        ["--identify", "--device", device] => {
            let mut client = open(device)?;
            let device = client.describe()?;
            println!(
                "{} {} on {}, firmware {}, protocol {}, {} rows by {} columns, {} layers, {} scalars, settings {:?}",
                device.vendor,
                device.model,
                device.board,
                device.version,
                device.protocol,
                device.rows,
                device.columns,
                device.layers,
                device.scalars,
                client.save_status()?
            );
            Ok(())
        }
        ["--backup", output, "--device", device] => {
            let model = read_model(&mut open(device)?)?;
            let bytes = record(&model)?;
            private_file(Path::new(output))?.write_all(&bytes)?;
            summary(&model);
            println!("Wrote {} byte record to {output}", bytes.len());
            Ok(())
        }
        ["--restore", input] => {
            let model = Model::decode_record(&fs::read(input)?).map_err(|_| "invalid record")?;
            summary(&model);
            println!("Preview only. Add --device <hidraw> --confirm-restore to write it.");
            Ok(())
        }
        ["--restore", input, "--device", device, "--confirm-restore"] => {
            let mut model =
                Model::decode_record(&fs::read(input)?).map_err(|_| "invalid record")?;
            while model.remap_step() {}
            let mut client = open(device)?;
            write_model(&mut client, &model)?;
            let back = read_model(&mut client)?;
            if record(&back)? != record(&model)? {
                return Err("readback differs from the restored record".into());
            }
            summary(&back);
            println!("Restored and verified by readback. Settings are live but not saved.");
            Ok(())
        }
        ["--save", "--device", device, "--confirm-save"] => {
            let state = open(device)?.save()?;
            println!("Save: {state:?}");
            if state == SaveState::Saved {
                Ok(())
            } else {
                Err("the keyboard did not verify the save".into())
            }
        }
        [
            "--enter-bootloader",
            "--device",
            device,
            "--confirm-request-page",
        ] => enter(&mut open(device)?),
        _ => Err(USAGE.into()),
    }
}

fn half_loaders(client: &mut Client<impl Transport>) -> Result<()> {
    use config_protocol::{Diagnostic, Request, Response};
    use defy_half_loader::survey::{RECORD, SIZE, Snapshot};
    let id = client.describe()?;
    if id.vendor != "dygma" || id.model != "defy" || id.board != "neuron-wireless" {
        return Err("expected a Defy wireless Neuron".into());
    }
    let records = client.call(&Request::Diagnostics(Diagnostic::HalfLoaders), |response| {
        let Response::Table(bytes) = response else {
            return None;
        };
        let data: &[u8; SIZE] = bytes.try_into().ok()?;
        Some([
            Snapshot::decode(&data[..RECORD])?,
            Snapshot::decode(&data[RECORD..])?,
        ])
    })?;
    let mut complete = true;
    for (side, snapshot) in ["Left", "Right"].into_iter().zip(records) {
        if let Some(fault) = snapshot.fault {
            complete = false;
            println!(
                "{side} probe stopped at step {} ({fault:?})",
                snapshot.stage
            );
            if snapshot.stage <= 3 && fault != defy_half_loader::survey::Fault::Layout {
                continue;
            }
        }
        let [
            device,
            loader,
            hardware,
            version,
            base,
            seal,
            app,
            available,
            erase,
            write,
            max,
        ] = snapshot.info;
        println!(
            "{side} device {device:#x}, loader {loader:#x}, hardware {hardware:#x}, version {version:#x}"
        );
        println!(
            "Flash {base:#x}, seal {seal:#x}, application {app:#x}, available {available}, erase {erase}, write {write}, maximum {max}"
        );
        if snapshot.fault.is_none() {
            if let Some((version, size, crc)) = snapshot.program() {
                println!(
                    "Seal reports version {version:#x}, {size} bytes, program CRC32 {crc:08x}"
                );
            } else {
                complete = false;
                println!("Invalid or unknown seal");
            }
        }
    }
    if !complete {
        return Err("incomplete half loader survey".into());
    }
    Ok(())
}
