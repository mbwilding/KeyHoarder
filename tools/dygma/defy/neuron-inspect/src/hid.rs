//! Settings and loader entry over the HID configuration interface. Backups are the same versioned
//! record the firmware stores, built on the host through the typed model.

mod switches;
mod update;

use config_client::{
    Client, Transport,
    hidraw::{self, Hidraw},
    model::{read_model, record, write_model},
};
use config_protocol::{LoaderState, LoaderStep, Maintenance, Request, Response, SaveState};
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
cargo flash-neuron --battery --device <hidraw>
cargo flash-neuron --check-switches [--device <hidraw> [--remaining <hex-mask>]]
cargo flash-neuron --check-loader-keys --device <hidraw> [--press]
cargo flash-neuron --backup <output.record> [--device <hidraw>]
cargo flash-neuron --restore <input.record> [--device <hidraw> --confirm-restore]
cargo flash-neuron --save [--device <hidraw> --confirm-save]
cargo flash-neuron --enter-bootloader [--device <hidraw> --confirm-request-page]
cargo flash-neuron --restart-neuron [--device <hidraw> --confirm-restart]
cargo flash-neuron --restart-halves [--device <hidraw> --confirm-restart]
cargo flash-neuron --left-recovery [--device <hidraw> --confirm-recovery]
cargo flash-neuron --update-defy <scanner.bin> [--device <hidraw> --backup <new-file> --write <sha256>]
cargo flash-neuron --right-recovery [--device <hidraw> --confirm-recovery]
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
    let keys = (0..model.key_count())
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

#[derive(Clone, Copy, Debug)]
enum Entry {
    Neuron,
    Update,
    Left,
    Right,
}

fn loader_step(
    client: &mut Client<impl Transport>,
    target: Entry,
    step: LoaderStep,
) -> Result<LoaderState> {
    let action = match target {
        Entry::Neuron => return Ok(client.loader(step)?),
        Entry::Update => Maintenance::UpdateHalves(step),
        Entry::Left => Maintenance::LeftRecovery(step),
        Entry::Right => Maintenance::RightRecovery(step),
    };
    Ok(client.call(&Request::Maintenance(action), |r| match r {
        Response::Loader(state) => Some(state),
        _ => None,
    })?)
}

fn check_loader_keys(client: &mut Client<impl Transport>, press: bool) -> Result<()> {
    use LoaderState::{KeyRequired, Unavailable, Waiting};
    use LoaderStep::{Arm, Status};
    require_defy(client)?;
    for target in [Entry::Left, Entry::Right, Entry::Neuron] {
        let expect = |client: &mut Client<_>, step, expected| -> Result<()> {
            let state = loader_step(client, target, step)?;
            if state != expected {
                return Err(format!(
                    "{target:?} {step:?} returned {state:?}, expected {expected:?}"
                )
                .into());
            }
            Ok(())
        };
        expect(client, Status, KeyRequired)?;
        expect(client, Arm, Waiting)?;
        if press && matches!(target, Entry::Neuron) {
            wait_for_key(client, target)?;
            println!("Top left key confirmed.");
        }
        // A second arm cancels an outstanding window. Never send Confirm.
        expect(client, Arm, Unavailable)?;
        expect(client, Status, KeyRequired)?;
        println!("{target:?} request armed and cancelled without loader entry.");
    }
    Ok(())
}

fn enter<T: Transport>(client: &mut Client<T>, target: Entry) -> Result<()> {
    match loader_step(client, target, LoaderStep::Arm)? {
        LoaderState::Waiting => {}
        state => return Err(format!("loader entry not armed: {state:?}").into()),
    }
    wait_for_key(client, target)?;
    let state = loader_step(client, target, LoaderStep::Confirm)?;
    println!("Loader entry: {state:?}");
    if state == LoaderState::Entering {
        Ok(())
    } else {
        Err("the keyboard did not enter the loader".into())
    }
}

fn wait_for_key(client: &mut Client<impl Transport>, target: Entry) -> Result<()> {
    if matches!(target, Entry::Left) {
        println!(
            "Tap the top right key on the right half. You have {} seconds.",
            crate::KEY_WINDOW.as_secs()
        );
    } else {
        println!("{}", crate::confirmation_prompt());
    }
    let deadline = Instant::now() + crate::KEY_WINDOW;
    while Instant::now() < deadline {
        match loader_step(client, target, LoaderStep::Status)? {
            LoaderState::Confirmed => return Ok(()),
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
        ["--update-defy", tail @ ..] => update::run(tail),
        ["--identify"]
        | ["--half-loaders"]
        | ["--check-switches"]
        | ["--restart-neuron" | "--restart-halves" | "--left-recovery" | "--right-recovery"]
        | ["--backup", _]
        | ["--save"]
        | ["--enter-bootloader"] => list(),
        ["--half-loaders", "--device", device] => half_loaders(&mut open(device)?),
        ["--battery", "--device", device] => {
            let mut client = open(device)?;
            require_defy(&mut client)?;
            let sides = client.call(&Request::Telemetry, |reply| match reply {
                Response::Telemetry(sides) => Some(sides),
                _ => None,
            })?;
            for (name, side) in ["Left", "Right"].into_iter().zip(sides) {
                println!("{name} {}", battery_summary(side));
            }
            Ok(())
        }
        ["--check-loader-keys", "--device", device] => check_loader_keys(&mut open(device)?, false),
        ["--check-loader-keys", "--device", device, "--press"] => {
            check_loader_keys(&mut open(device)?, true)
        }
        ["--check-switches", "--device", device] => switches::run(&mut open(device)?, None),
        ["--check-switches", "--device", device, "--remaining", mask] => {
            switches::run(&mut open(device)?, Some(u128::from_str_radix(mask, 16)?))
        }
        ["--identify", "--device", device] => {
            let mut client = open(device)?;
            let device = client.describe()?;
            let defy = device.vendor == "dygma"
                && device.model == "defy"
                && device.board == "neuron-wireless";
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
            if defy {
                match client.call(&Request::Telemetry, |reply| match reply {
                    Response::Telemetry(sides) => Some(sides),
                    _ => None,
                }) {
                    Ok(sides) => {
                        for (name, side) in ["Left", "Right"].into_iter().zip(sides) {
                            println!("{name} scanner version: {}", scanner_version(side));
                        }
                    }
                    Err(error) => eprintln!("Scanner versions unavailable ({error})"),
                }
            }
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
        ] => enter(&mut open(device)?, Entry::Neuron),
        [
            what @ ("--left-recovery" | "--right-recovery"),
            "--device",
            device,
            "--confirm-recovery",
        ] => {
            let mut client = open(device)?;
            require_defy(&mut client)?;
            enter(
                &mut client,
                if *what == "--left-recovery" {
                    Entry::Left
                } else {
                    Entry::Right
                },
            )
        }
        [
            what @ ("--restart-neuron" | "--restart-halves"),
            "--device",
            device,
            "--confirm-restart",
        ] => {
            let mut client = open(device)?;
            require_defy(&mut client)?;
            let action = match *what {
                "--restart-neuron" => Maintenance::RestartController,
                _ => Maintenance::RestartHalves,
            };
            client.call(&Request::Maintenance(action), |r| {
                (r == Response::Done).then_some(())
            })?;
            println!("{action:?} acknowledged. Check the links after restart.");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn require_defy(client: &mut Client<impl Transport>) -> Result<()> {
    let id = client.describe()?;
    if id.vendor != "dygma" || id.model != "defy" || id.board != "neuron-wireless" {
        return Err("expected a Defy wireless Neuron".into());
    }
    Ok(())
}

fn scanner_version(side: config_protocol::Side) -> String {
    match (side.connected, side.version) {
        (false, _) => "disconnected".into(),
        (true, None) => "not reported".into(),
        (true, Some(version)) => format!("0x{version:08x}"),
    }
}

#[test]
fn scanner_version_requires_a_connected_reporting_half() {
    let mut side = config_protocol::Side {
        connected: true,
        ..Default::default()
    };
    assert_eq!(scanner_version(side), "not reported");
    side.version = Some(0x1234);
    assert_eq!(scanner_version(side), "0x00001234");
    side.connected = false;
    assert_eq!(scanner_version(side), "disconnected");
}

fn battery_summary(side: config_protocol::Side) -> String {
    if !side.connected {
        return "disconnected".into();
    }
    let link = match side.device {
        1 | 2 => "cable",
        3 | 4 => "RF",
        9 | 10 => "relay",
        _ => "unknown link",
    };
    if keyboards::Controller::NeuronWireless
        .battery_reading()
        .switch_off(
            side.link() == Some(config_protocol::Link::Cable),
            side.status,
            side.level,
        )
    {
        return format!(
            "{link} ({}), battery level unknown, check the battery switch (reports full and 1%)",
            side.device
        );
    }
    if side.status == Some(2)
        && let Some(raw @ 0..=99) = side.level
    {
        return format!(
            "{link} ({}), battery full (separate level reading {raw}%)",
            side.device
        );
    }
    let level = side
        .level
        .filter(|&n| n <= 100)
        .map_or_else(|| "unknown".to_owned(), |n| format!("{n}%"));
    let status = match side.status {
        Some(0) => "on battery",
        Some(1) => "charging",
        Some(2) => "full",
        _ => "status unknown",
    };
    format!("{link} ({}), battery {level}, {status}", side.device)
}

#[test]
fn battery_summary_distinguishes_link_and_charge() {
    let mut side = config_protocol::Side {
        connected: true,
        device: 2,
        level: Some(1),
        status: Some(2),
        ..Default::default()
    };
    assert_eq!(
        battery_summary(side),
        "cable (2), battery level unknown, check the battery switch (reports full and 1%)"
    );
    side.level = Some(20);
    assert_eq!(
        battery_summary(side),
        "cable (2), battery full (separate level reading 20%)"
    );
    side.level = Some(1);
    side.status = Some(1);
    assert_eq!(battery_summary(side), "cable (2), battery 1%, charging");
    side.device = 4;
    side.level = Some(100);
    side.status = Some(0);
    assert_eq!(battery_summary(side), "RF (4), battery 100%, on battery");
    side.level = Some(255);
    side.status = Some(4);
    assert_eq!(
        battery_summary(side),
        "RF (4), battery unknown, status unknown"
    );
    side.connected = false;
    assert_eq!(battery_summary(side), "disconnected");
}

fn half_loaders(client: &mut Client<impl Transport>) -> Result<()> {
    use config_protocol::{Diagnostic, Request, Response};
    use dygma_half_loader::survey::{RECORD, SIZE, Snapshot};
    require_defy(client)?;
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
            if snapshot.stage <= 3 && fault != dygma_half_loader::survey::Fault::Layout {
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
