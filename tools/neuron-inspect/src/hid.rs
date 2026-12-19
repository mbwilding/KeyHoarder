//! Settings and loader entry over the HID configuration interface. Backups are the same versioned
//! record the firmware stores, built on the host through the typed model.

use config_client::{
    Client, Transport,
    hidraw::{self, Hidraw},
    model::{read_model, record, write_model},
};
use config_protocol::{LoaderState, LoaderStep, SaveState};
use focus_protocol::{LAYER_NAMES_COUNT, Model, image};
use neuron_inspect::{Result, replay};
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

pub const USAGE: &str = "cargo flash-neuron --hid-identify [--device <hidraw>]
cargo flash-neuron --hid-backup <output.record> [--device <hidraw>]
cargo flash-neuron --hid-restore <input.record> [--device <hidraw> --confirm-restore]
cargo flash-neuron --hid-save [--device <hidraw> --confirm-save]
cargo flash-neuron --hid-enter-bootloader [--device <hidraw> --confirm-request-page]
cargo flash-neuron --import-bazecor <export.json> <output.record>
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
    println!("Press and release the top left key on the left half within 30 seconds.");
    let deadline = Instant::now() + Duration::from_secs(30);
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
        ["--hid-identify"] | ["--hid-backup", _] | ["--hid-save"] | ["--hid-enter-bootloader"] => {
            list()
        }
        ["--hid-identify", "--device", device] => {
            let device = open(device)?.describe()?;
            println!(
                "{} {} protocol {}, {} rows by {} columns, {} layers, {} scalars",
                device.keyboard,
                device.firmware,
                device.protocol,
                device.rows,
                device.columns,
                device.layers,
                device.scalars
            );
            Ok(())
        }
        ["--hid-backup", output, "--device", device] => {
            let model = read_model(&mut open(device)?)?;
            let bytes = record(&model)?;
            private_file(Path::new(output))?.write_all(&bytes)?;
            summary(&model);
            println!("Wrote {} byte record to {output}", bytes.len());
            Ok(())
        }
        ["--hid-restore", input] => {
            let model = Model::decode_record(&fs::read(input)?).map_err(|_| "invalid record")?;
            summary(&model);
            println!("Preview only. Add --device <hidraw> --confirm-restore to write it.");
            Ok(())
        }
        [
            "--hid-restore",
            input,
            "--device",
            device,
            "--confirm-restore",
        ] => {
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
        ["--hid-save", "--device", device, "--confirm-save"] => {
            let state = open(device)?.save()?;
            println!("Save: {state:?}");
            if state == SaveState::Saved {
                Ok(())
            } else {
                Err("the keyboard did not verify the save".into())
            }
        }
        [
            "--hid-enter-bootloader",
            "--device",
            device,
            "--confirm-request-page",
        ] => enter(&mut open(device)?),
        ["--import-bazecor", export, output] => {
            let mut upload = Vec::new();
            let pages = replay::profile_image(&fs::read(export)?, &mut upload)?;
            let focus = image::restore(&pages).map_err(|_| "invalid profile")?;
            let bytes = record(focus.model())?;
            private_file(Path::new(output))?.write_all(&bytes)?;
            summary(focus.model());
            println!("Wrote {} byte record to {output}", bytes.len());
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
