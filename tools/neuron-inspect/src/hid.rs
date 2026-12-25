//! Settings and loader entry over the HID configuration interface. Backups are the same versioned
//! record the firmware stores, built on the host through the typed model.

mod dock;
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
cargo flash-neuron --dock-links --device <hidraw>
cargo flash-neuron --watch-dock <slot>
cargo flash-neuron --half-links [--device <hidraw>]
cargo flash-neuron --watch-half-links [--device <hidraw>]
cargo flash-neuron --check-switches [--device <hidraw> [--remaining <hex-mask>]]
cargo flash-neuron --check-loader-keys --device <hidraw> [--press]
cargo flash-neuron --backup <output.record> [--device <hidraw>]
cargo flash-neuron --restore <input.record> [--device <hidraw> --confirm-restore]
cargo flash-neuron --save [--device <hidraw> --confirm-save]
cargo flash-neuron --enter-bootloader [--device <hidraw> --confirm-request-page]
cargo flash-neuron --radio-status --device <hidraw>
cargo flash-neuron --test-rf --device <hidraw> --confirm-restart
cargo flash-neuron --test-ble --device <hidraw> --confirm-restart
cargo flash-neuron --test-pair --device <hidraw> --confirm-restart
cargo flash-neuron --test-devices --device <hidraw> --confirm-bond-storage
cargo flash-neuron --restart-neuron [--device <hidraw> --confirm-restart]
cargo flash-neuron --restart-halves [--device <hidraw> --confirm-restart]
cargo flash-neuron --left-recovery [--device <hidraw> --confirm-recovery]
cargo flash-neuron --update-defy <stock.bin> <scanner.bin> [--controller <release.hex> <radio.hex> <neuron.elf>] [--device <hidraw> --backup <new.record> --write <scanner-sha256> [<controller-sha256>]]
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
        Entry::Update => Maintenance::UpdateDefy(step),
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
        | ["--half-links" | "--watch-half-links"]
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
        ["--watch-dock", slot] => dock::watch(slot),
        ["--dock-links", "--device", device] => dock::read(device),
        ["--half-links", "--device", device] => half_links(&mut open(device)?),
        ["--watch-half-links", "--device", device] => watch_links(&mut open(device)?),
        ["--check-loader-keys", "--device", device] => check_loader_keys(&mut open(device)?, false),
        ["--check-loader-keys", "--device", device, "--press"] => {
            check_loader_keys(&mut open(device)?, true)
        }
        ["--check-switches", "--device", device] => switches::run(&mut open(device)?, None),
        ["--check-switches", "--device", device, "--remaining", mask] => {
            switches::run(&mut open(device)?, Some(u128::from_str_radix(mask, 16)?))
        }
        ["--radio-status", "--device", device] => {
            let mut client = open(device)?;
            require_defy(&mut client)?;
            radio_report(&mut client, None)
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
            "--test-devices",
            "--device",
            device,
            "--confirm-bond-storage",
        ] => {
            let mut client = open(device)?;
            require_defy(&mut client)?;
            test_radio(device, client, Maintenance::TestDevices)
        }
        [
            what @ ("--restart-neuron" | "--restart-halves" | "--test-rf" | "--test-ble"
            | "--test-pair"),
            "--device",
            device,
            "--confirm-restart",
        ] => {
            let mut client = open(device)?;
            require_defy(&mut client)?;
            let action = match *what {
                "--test-rf" => Maintenance::TestRf,
                "--test-ble" => Maintenance::TestBle,
                "--test-pair" => Maintenance::TestPair,
                "--restart-neuron" => Maintenance::RestartController,
                _ => Maintenance::RestartHalves,
            };
            if matches!(
                action,
                Maintenance::TestRf | Maintenance::TestBle | Maintenance::TestPair
            ) {
                return test_radio(device, client, action);
            }
            client.call(&Request::Maintenance(action), |r| {
                (r == Response::Done).then_some(())
            })?;
            println!("{action:?} acknowledged. Check the links after restart.");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn test_radio(device: &str, mut client: Client<Hidraw>, action: Maintenance) -> Result<()> {
    use crate::enumeration::Watch;
    use dygma_device::defy::trial::{Mode, typing};
    let mode = match action {
        Maintenance::TestRf => Mode::Rf,
        Maintenance::TestBle => Mode::Ble,
        Maintenance::TestPair => Mode::Pair,
        Maintenance::TestDevices => Mode::Devices,
        _ => return Err(USAGE.into()),
    };
    let watch = Watch::hid(Path::new(device))?;
    if !matches!(client.save_status()?, SaveState::Loaded | SaveState::Saved) {
        return Err("expected saved settings before the radio trial".into());
    }
    let before = record(&read_model(&mut client)?)?;
    if Watch::hid(Path::new(device))? != watch {
        return Err("Defy identity changed before restart".into());
    }
    client.call(&Request::Maintenance(action), |r| {
        (r == Response::Done).then_some(())
    })?;
    drop(client);
    println!("{mode:?} trial acknowledged. Waiting for wired mode.");
    if mode == Mode::Devices {
        println!(
            "Within {} seconds, tap a top row slot on the left. Skip the outer corner, then count 1 to 5. Empty slots pair and save. Occupied slots reconnect. To forget a device, hold the key below its slot for three seconds. Release it, then choose another slot or tap the outer left corner to exit.",
            typing::MENU_SECONDS
        );
    }
    if mode.typing() {
        println!(
            "For a new pairing choose the keyboard within 60 seconds. Saved device mode adds the selected slot number to its name. Type the six digits privately within 28 seconds of connecting. Use the top row or right number pad without a layer key.\nCancel  1  2  3  4  5  6     7  8  9  0  .  .  Delete\n                             .  .  7  8  9  .  .\n                             .  .  4  5  6  0  .\n                                .  1  2  3  .  .\nRelease the sixth digit to submit. To return to USB, hold both outer top corners for one second and release. USB returns automatically after {} seconds of typing.",
            typing::SECONDS
        );
    }
    let path = watch.wait_for_hid(if mode.typing() {
        u64::from(mode.deadline()) + 15
    } else {
        30
    })?;
    let mut client = open(path.to_str().ok_or(USAGE)?)?;
    require_defy(&mut client)?;
    let state = client.save_status()?;
    let after = record(&read_model(&mut client)?)?;
    if state != SaveState::Loaded || after != before {
        let _ = radio_report(&mut client, Some(mode)).map_err(|e| eprintln!("{e}"));
        return Err(format!(
            "settings after restart: {state:?}, {} bytes before, {} after, contents match: {}",
            before.len(),
            after.len(),
            after == before
        )
        .into());
    }
    println!(
        "Wired mode returned on {} with {} matching settings bytes.",
        path.display(),
        before.len()
    );
    half_links(&mut client)?;
    radio_report(&mut client, Some(mode))
}

fn radio_report(
    client: &mut Client<impl Transport>,
    expected: Option<dygma_device::defy::trial::Mode>,
) -> Result<()> {
    use dygma_device::defy::trial::{Mode, Report, typing};
    let report = client.call(
        &Request::Maintenance(Maintenance::RadioStatus),
        |response| {
            let Response::Table(bytes) = response else {
                return None;
            };
            Report::from_bytes(bytes)
        },
    )?;
    if expected.is_some_and(|mode| mode != report.mode) {
        return Err("radio report belongs to the wrong test".into());
    }
    if !report.passed() {
        let hint = trial_failure(report);
        return Err(format!(
            "{:?} trial failed at {} with result {:#x}, detail {:#x}.{hint}",
            report.mode, report.stage, report.result, report.detail
        )
        .into());
    }
    match report.mode {
        Mode::Rf
            if let Some([left, right]) =
                dygma_device::defy::trial::rf_typing::decode(report.detail) =>
        {
            println!(
                "RF matrix reports received. Left {left}, right {right}. These counts include empty reports."
            )
        }
        Mode::Rf => println!(
            "RF gateway completed {} service turns. RADIO state mask {:#06x}. No wireless keyboard data was used.",
            report.detail & 0xffff,
            report.detail >> 16
        ),
        Mode::Ble => println!(
            "Bluetooth HID registration and advertising completed. S140 reported RAM base {:#010x}. Pairing was disabled.",
            report.detail
        ),
        Mode::Bluetooth | Mode::Devices if report.detail == 0 => {
            println!("Exited the device menu without changing a slot.")
        }
        Mode::Bluetooth | Mode::Devices if report.detail & 0xffff == 0 => {
            println!("Forgot Bluetooth device {}.", report.detail >> 16)
        }
        Mode::Pair | Mode::Devices | Mode::Bluetooth => println!(
            "Authenticated Bluetooth session ended {}. S140 accepted {} HID reports (capped at {}). Scanner reconnects during typing on sockets 1 and 2 were {} and {} (capped at 255). {}",
            match report.detail & (typing::CORNERS | typing::EXPIRED) {
                typing::CORNERS => "by the two corner keys",
                typing::EXPIRED => "at the time limit",
                _ => "on disconnection",
            },
            report.detail & typing::REPORTS,
            typing::REPORTS,
            (report.detail >> 16) & 0xff,
            report.detail >> 24,
            if matches!(report.mode, Mode::Devices | Mode::Bluetooth) {
                "Device slot saved."
            } else {
                "No bond was saved."
            }
        ),
    }
    Ok(())
}

fn trial_failure(mut report: dygma_device::defy::trial::Report) -> String {
    use dygma_device::defy::trial::{Mode, Stage, entry, menu};
    if (report.mode, report.stage, report.result) == (Mode::Devices, Stage::TIMEOUT, 7) {
        let detail = report.detail;
        let mut message = String::from(" No slot selected before the menu closed.");
        message.push_str(if detail & menu::READY == 0 {
            " Both scanners never reported all keys released together."
        } else if detail & menu::SELECTING != 0 {
            " A slot press began but did not complete."
        } else if detail & menu::PRESSED != 0 {
            " A press was seen but did not start a slot selection."
        } else {
            " No press was seen."
        });
        if detail & menu::INTERRUPTED != 0 {
            message.push_str(" Scanner reporting was interrupted.");
        }
        if detail & entry::COUNTERS != 0 {
            message.push_str(&format!(
                " Scanner handshakes on sockets 1 and 2 were {} and {} (capped at 255).",
                (detail >> 16) & 255,
                detail >> 24
            ));
        }
        return message;
    }
    if !report.mode.typing() || (report.stage, report.result) != (Stage::TIMEOUT, 2) {
        return trial_hint(report).into();
    }
    let detail = report.detail;
    report.detail &= 0xff;
    let mut message = trial_hint(report).to_owned();
    if detail & entry::COUNTERS != 0 {
        message.push_str(&format!(
            " Accepted {} of 6 digits. Scanner reconnects during authentication on sockets 1 and 2 were {} and {} (capped at 255).",
            (detail >> 8) & 7, (detail >> 16) & 255, detail >> 24
        ));
    }
    for (flag, text) in [
        (entry::EARLY, " A key was held before entry was ready."),
        (
            entry::IGNORED,
            " An unmapped or simultaneous press was ignored.",
        ),
        (entry::CORRECTED, " Delete removed a digit."),
    ] {
        if detail & flag != 0 {
            message.push_str(text);
        }
    }
    message
}

#[test]
fn timeout_shows_counts_and_input_issues_only_for_pairing() {
    use dygma_device::defy::trial::{Mode, Report, Stage, entry, with_reconnects};
    let report = Report {
        mode: Mode::Pair,
        stage: Stage::TIMEOUT,
        result: 2,
        detail: with_reconnects(
            entry::INCOMPLETE | 4 << 8 | entry::COUNTERS | entry::IGNORED,
            [30, 6],
            [34, 900],
        ),
    };
    let message = trial_failure(report);
    assert!(message.contains("fewer than six"));
    assert!(message.contains("4 of 6"));
    assert!(message.contains("4 and 255"));
    assert!(message.contains("ignored"));
    assert!(!message.contains("Delete"));
    assert_eq!(
        trial_failure(Report {
            mode: Mode::Ble,
            ..report
        }),
        ""
    );
}

fn trial_hint(report: dygma_device::defy::trial::Report) -> &'static str {
    use dygma_device::defy::trial::{Stage, entry, storage};
    if !report.mode.typing() {
        return "";
    }
    match (report.stage, report.result, report.detail) {
        (Stage::SETTINGS, 3, 0) => " Power or loader check failed. No storage access.",
        (Stage::SETTINGS, 3, storage::NO_VBUS) => " USB cable power is absent.",
        (Stage::SETTINGS, 3, storage::REMOVED) => " USB power was interrupted.",
        (Stage::SETTINGS, 3, storage::POWER_WARNING) => " The Neuron reported a power warning.",
        (Stage::SETTINGS, 3, storage::USB_RESET) => " A USB reset was pending.",
        (Stage::SETTINGS, 3, storage::WATCHDOG) => " The watchdog was running.",
        (Stage::SETTINGS, 3, storage::USB_ACTIVE) => " USB data was still enabled.",
        (Stage::SETTINGS, 3, storage::USB_NOT_READY) => " The USB regulator was not ready.",
        (Stage::SETTINGS, 3, storage::LOADER) => {
            " The loader or its request page failed validation."
        }
        (Stage::SETTINGS, 4, 0) => {
            " Bluetooth pages could not be read or recognised. No pages erased."
        }
        (Stage::SETTINGS, 5, 0) => " Forget could not be verified. Check the selected device.",
        (Stage::SETTINGS, 6, 0) => {
            " Saving could not be verified. The host may need to forget this keyboard."
        }
        (Stage::SECURITY, 4, 0x114) => " The key request did not match the saved device identity.",
        (Stage::SECURITY, 4, 0x214) => " The host requested a different key identifier.",
        (Stage::SECURITY, 4, 0x314) => " The host requested unsupported security information.",
        (Stage::SECURITY, 4, 0x14) => " The host did not authenticate with the selected slot.",
        (Stage::CONNECT, 1, 0x26) => " Advertising ended before a host connected.",
        (Stage::PASSKEY, 3, 0) => " The top left key cancelled entry.",
        (Stage::PASSKEY, 4, 0) => " A scanner was unavailable during entry. Check both cables.",
        (Stage::PASSKEY, 4, 1) => " The left scanner did not report keys for one second.",
        (Stage::PASSKEY, 4, 2) => " The right scanner did not report keys for one second.",
        (Stage::PASSKEY, 4, 3) => " Both scanners stopped reporting keys for one second.",
        (Stage::PASSKEY, 7, 0) => " Release all keys before starting Bluetooth.",
        (Stage::PASSKEY, 7, 1) => " The left scanner was unavailable before advertising.",
        (Stage::PASSKEY, 7, 2) => " The right scanner was unavailable before advertising.",
        (Stage::PASSKEY, 7, 3) => " Neither scanner was ready before advertising.",
        (Stage::SECURITY, 1, 0x13) => " The host did not offer compatible secure pairing.",
        (Stage::SECURITY, 0x81, 0x19) => " Passkey entry failed.",
        (Stage::FAULT, 0xffff_ff01, _) => " The pairing firmware panicked.",
        (Stage::FAULT, 0xffff_ff02, _) => " The processor faulted. Detail is the program counter.",
        (Stage::TIMEOUT, 1, 0x10) => " The reset timer fired during Bluetooth startup.",
        (Stage::TIMEOUT, 1, 0x31) => " The reset timer fired before advertising.",
        (Stage::TIMEOUT, 1, 0x73) => " The reset timer fired while waiting for a host.",
        (Stage::TIMEOUT, 1, 0x7e) => " The reset timer fired during authentication.",
        (Stage::TIMEOUT, 1, 0xae) => " The reset timer fired during the typing test.",
        (Stage::TIMEOUT, 2, entry::REQUEST) => " The host did not reach the passkey request.",
        (Stage::TIMEOUT, 2, entry::INITIAL_RELEASE) => {
            " Waiting for a clean release before entry timed out."
        }
        (Stage::TIMEOUT, 2, entry::EMPTY) => " No digits registered before the deadline.",
        (Stage::TIMEOUT, 2, entry::FINAL_RELEASE) => {
            " All digits registered but release was not confirmed."
        }
        (Stage::TIMEOUT, 2, entry::INCOMPLETE) => {
            " Entry started but fewer than six digits registered."
        }
        (Stage::TIMEOUT, 2, entry::SUBMITTED) => {
            " All digits were submitted but authentication timed out."
        }
        (Stage::TIMEOUT, 3, 0x31) => " Session key generation timed out before advertising.",
        (Stage::TIMEOUT, 4, 0x73) => " No connection event arrived within 61 seconds.",
        (Stage::HID, 4, 0) => " Authentication succeeded but no notifications were accepted.",
        _ => "",
    }
}

#[test]
fn menu_timeouts_distinguish_an_interrupted_selection_from_no_input() {
    use dygma_device::defy::trial::{Mode, Report, Stage, entry, menu, with_reconnects};
    let hint = |detail| {
        trial_failure(Report {
            mode: Mode::Devices,
            stage: Stage::TIMEOUT,
            result: 7,
            detail,
        })
    };
    assert!(hint(1).contains("never reported"));
    assert!(hint(menu::READY).contains("No press"));
    assert!(hint(menu::READY | menu::PRESSED).contains("did not start"));
    let text = hint(with_reconnects(
        menu::READY | menu::SELECTING | menu::INTERRUPTED | entry::COUNTERS,
        [0; 2],
        [1, 4],
    ));
    assert!(text.contains("did not complete"));
    assert!(text.contains("interrupted"));
    assert!(text.contains("1 and 4"));
}

#[test]
fn device_storage_distinguishes_power_from_loader_failures() {
    use dygma_device::defy::trial::{Mode, Report, Stage, storage};
    let hint = |detail| {
        trial_hint(Report {
            mode: Mode::Devices,
            stage: Stage::SETTINGS,
            result: 3,
            detail,
        })
    };
    assert!(hint(storage::NO_VBUS).contains("cable"));
    assert!(hint(storage::USB_ACTIVE).contains("USB data"));
    assert!(hint(storage::LOADER).contains("loader"));
    assert_eq!(hint(0xff), "");
}

#[test]
fn pairing_timeout_distinguishes_startup_from_waiting_for_a_host() {
    use dygma_device::defy::trial::{Mode, Report, Stage};
    let hint = |result, detail| {
        trial_hint(Report {
            mode: Mode::Pair,
            stage: Stage::TIMEOUT,
            result,
            detail,
        })
    };
    assert!(hint(1, 0x31).contains("before advertising"));
    assert!(hint(3, 0x31).contains("before advertising"));
    assert!(hint(1, 0x73).contains("host"));
    assert!(hint(4, 0x73).contains("connection event"));
}

#[test]
fn passkey_hints_distinguish_cancellation_from_a_lost_scanner() {
    use dygma_device::defy::trial::{Mode, Report, Stage};
    let report = Report {
        mode: Mode::Pair,
        stage: Stage::PASSKEY,
        result: 3,
        detail: 0,
    };
    assert!(trial_hint(report).contains("cancelled"));
    assert!(
        trial_hint(Report {
            result: 4,
            ..report
        })
        .contains("scanner")
    );
    assert_eq!(
        trial_hint(Report {
            result: 1,
            ..report
        }),
        ""
    );
    assert_eq!(
        trial_hint(Report {
            mode: Mode::Ble,
            ..report
        }),
        ""
    );
}

fn require_defy(client: &mut Client<impl Transport>) -> Result<()> {
    let id = client.describe()?;
    if id.vendor != "dygma" || id.model != "defy" || id.board != "neuron-wireless" {
        return Err("expected a Defy wireless Neuron".into());
    }
    Ok(())
}

struct LinkReport {
    details: String,
    counters: String,
    transfers: [u32; 2],
}

#[derive(Default)]
struct Traffic {
    previous: Option<[u32; 2]>,
    quiet: [bool; 2],
}

impl Traffic {
    fn observe(&mut self, current: [u32; 2]) -> String {
        let mut changes = String::new();
        if let Some(previous) = self.previous.replace(current) {
            for (i, quiet) in self.quiet.iter_mut().enumerate() {
                let stopped = current[i] == previous[i];
                if stopped != *quiet {
                    let status = if stopped {
                        "no regular transfers since the previous sample"
                    } else {
                        "regular transfers resumed"
                    };
                    changes.push_str(&format!("Socket {} {status}\n", i + 1));
                    *quiet = stopped;
                }
            }
        }
        changes
    }
}

fn battery_trace(bytes: &[u8]) -> Option<String> {
    use dygma_device::diagnostic_wire::{BATTERY_MAGIC, BATTERY_SAMPLES};
    use std::fmt::Write;
    let bytes = bytes.strip_prefix(&BATTERY_MAGIC)?;
    let (samples, tail) = bytes.as_chunks::<12>();
    if samples.len() != BATTERY_SAMPLES || !tail.is_empty() {
        return None;
    }
    let mut text = String::new();
    for (i, sample) in samples.iter().enumerate() {
        if *sample == [0; 12] {
            continue;
        }
        let count = u32::from_le_bytes(*sample.first_chunk()?);
        let ms = u32::from_le_bytes(*sample[4..].first_chunk()?);
        let hand = if i < 4 { "Left" } else { "Right" };
        let link = if i & 2 == 0 { "cable" } else { "RF" };
        write!(text, "{hand} {link} at {ms} ms (sample {count}) ").ok()?;
        let [len, value, lo, hi] = *sample.last_chunk()?;
        match (i % 2, len, lo, hi) {
            (1, 1, 0, 0) => write!(text, "status {value}").ok()?,
            (0, 1, 0, 0) | (0, 3, _, _) => {
                if value <= 100 {
                    write!(text, "level {value}%").ok()?;
                } else {
                    write!(text, "level unavailable (raw {value})").ok()?;
                }
                if len == 3 {
                    write!(text, ", {} mV", u16::from_le_bytes([lo, hi])).ok()?;
                }
            }
            _ => return None,
        }
        text.push('\n');
    }
    Some(text)
}

fn link_report(bytes: &[u8]) -> Option<LinkReport> {
    use dygma_device::diagnostic_wire::{EXTRA_WORDS, LENGTHS, LIVE_WORDS, VERSION};
    use std::fmt::Write;

    let (bytes, rf) = bytes.split_at_checked(2 * (6 + 2 * 11 + EXTRA_WORDS))?;
    let (rf, trace) = if rf.len() > 16 {
        (&rf[..16], battery_trace(&rf[16..])?)
    } else if matches!(rf.len(), 0 | 16) {
        (rf, String::new())
    } else {
        return None;
    };
    let (words, tail) = bytes.as_chunks::<2>();
    let words: &[[u8; 2]; 6 + 2 * 11 + EXTRA_WORDS] = words.try_into().ok()?;
    let words = words.map(u16::from_le_bytes);
    if !tail.is_empty() || words[0] != VERSION {
        return None;
    }
    let mut counters = String::new();
    let mut transfers = [0u32; 2];
    let mut report = format!("Initial reset mask {:#04b}\n", words[5]);
    let sockets = words[6..28].as_chunks::<11>().0;
    let counts = words[28 + 2 * LIVE_WORDS..]
        .as_chunks::<{ 2 * LENGTHS.len() }>()
        .0;
    for (i, (socket, lengths)) in sockets.iter().zip(counts).enumerate() {
        let [
            armed,
            ends,
            first,
            last,
            overflow,
            rejected,
            side,
            connected,
            expired,
            last_ms,
            state,
        ] = *socket;
        let side = match side {
            0 => "unknown",
            1 => "left",
            2 => "right",
            _ => return None,
        };
        writeln!(counters, "Socket {} ({side}) connections {connected}, expired {expired}, overflow {overflow}, rejected {rejected}", i+1).ok()?;
        writeln!(report, "Socket {} first side {side}, connections {connected}, expired {expired}, state {state:#06x}", i+1).ok()?;
        writeln!(report, "  Armed {armed}, transfers {ends}, first length {first}, last length {last}, last ms {last_ms}, overflow {overflow}, rejected {rejected}").ok()?;
        report.push_str("  Transfers by length");
        let counts: [u32; LENGTHS.len()] = std::array::from_fn(|j| {
            u32::from(lengths[2 * j]) | (u32::from(lengths[2 * j + 1]) << 16)
        });
        for (label, count) in LENGTHS.iter().zip(counts) {
            write!(report, " {label}={count}").ok()?;
        }
        let [empty, short, headers, one, two, three, four, other, _] = counts;
        transfers[i] = [headers, one, two, three, four]
            .into_iter()
            .fold(0, u32::wrapping_add);
        writeln!(
            counters,
            "  Empty {empty}, one byte {short}, other lengths {other}"
        )
        .ok()?;
        report.push('\n');
    }
    for (hand, data) in ["Left", "Right"].into_iter().zip(rf.as_chunks::<8>().0) {
        let [up, down, read, send] =
            core::array::from_fn(|i| u16::from_le_bytes([data[2 * i], data[2 * i + 1]]));
        let line = format!(
            "{hand} RF connections {up}, disconnects {down}, read errors {read}, send errors {send}\n"
        );
        counters.push_str(&line);
        report.push_str(&line);
    }
    report.push_str(&trace);
    counters.push_str(&trace);
    Some(LinkReport {
        details: report,
        counters,
        transfers,
    })
}

fn read_links(client: &mut Client<impl Transport>) -> Result<LinkReport> {
    use config_protocol::{Diagnostic, Request, Response};
    Ok(
        client.call(&Request::Diagnostics(Diagnostic::Spi), |response| {
            let Response::Table(bytes) = response else {
                return None;
            };
            link_report(bytes)
        })?,
    )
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
    if side.battery_switch_off() {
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

fn half_links(client: &mut Client<impl Transport>) -> Result<()> {
    require_defy(client)?;
    print!("{}", read_links(client)?.details);
    Ok(())
}

fn watch_links(client: &mut Client<impl Transport>) -> Result<()> {
    require_defy(client)?;
    let start = Instant::now();
    let mut last = String::new();
    let mut traffic = Traffic::default();
    loop {
        let report = read_links(client)?;
        let changes = traffic.observe(report.transfers);
        let counters = report.counters;
        if counters != last || !changes.is_empty() {
            println!("After {} seconds", start.elapsed().as_secs());
            print!("{counters}{changes}");
            last = counters;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn half_loaders(client: &mut Client<impl Transport>) -> Result<()> {
    use config_protocol::{Diagnostic, Request, Response};
    use defy_half_loader::survey::{RECORD, SIZE, Snapshot};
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

#[test]
fn quiet_links_report_transitions_once_and_handle_wrap() {
    let mut traffic = Traffic::default();
    assert!(traffic.observe([u32::MAX, 0]).is_empty());
    assert!(traffic.observe([0, 1]).is_empty());
    assert!(traffic.observe([0, 2]).contains("Socket 1 no regular"));
    assert!(traffic.observe([0, 3]).is_empty());
    let changed = traffic.observe([1, 3]);
    assert!(changed.contains("Socket 1 regular transfers resumed"));
    assert!(changed.contains("Socket 2 no regular"));
}

#[test]
fn link_snapshot_keeps_socket_order_and_wide_counts() {
    let mut words = [0u16; 80];
    words[0] = 2;
    words[12] = 2;
    words[23] = 1;
    words[24] = 3;
    words[48] = 10;
    words[49] = 1;
    words[78] = 11;
    let mut bytes = words
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let report = link_report(&bytes).unwrap();
    assert_eq!(report.transfers, [65546, 0]);
    bytes[30] = 1;
    assert_eq!(report.counters, link_report(&bytes).unwrap().counters);
    bytes[26] = 1;
    assert_ne!(report.counters, link_report(&bytes).unwrap().counters);
    let (one, two) = report.details.split_once("Socket 2").unwrap();
    assert!(one.contains("first side right, connections 0"));
    assert!(one.contains(" 2=65546 "));
    assert!(two.contains("first side left, connections 3"));
    assert!(two.contains(" invalid=11"));
    assert!(link_report(&bytes[..158]).is_none());
    assert!(link_report(&bytes[..159]).is_none());
    bytes.extend((256u16..264).flat_map(u16::to_le_bytes));
    assert!(link_report(&bytes[..175]).is_none());
    let rf = link_report(&bytes).unwrap();
    assert!(
        rf.details
            .contains("Left RF connections 256, disconnects 257, read errors 258, send errors 259")
    );
    assert!(
        rf.counters.contains(
            "Right RF connections 260, disconnects 261, read errors 262, send errors 263"
        )
    );
    bytes.extend_from_slice(b"BAT1");
    bytes.extend_from_slice(&[2, 0, 0, 0, 42, 0, 0, 0, 3, 1, 0xa0, 0x0f]);
    bytes.extend_from_slice(&[1, 0, 0, 0, 60, 0, 0, 0, 1, 2, 0, 0]);
    bytes.extend_from_slice(&[0; 48]);
    bytes.extend_from_slice(&[3, 0, 0, 0, 80, 0, 0, 0, 1, 254, 0, 0]);
    bytes.extend_from_slice(&[0; 12]);
    let trace = link_report(&bytes).unwrap();
    assert!(
        trace
            .details
            .contains("Left cable at 42 ms (sample 2) level 1%, 4000 mV")
    );
    assert!(
        trace
            .counters
            .contains("Left cable at 60 ms (sample 1) status 2")
    );
    assert!(
        trace
            .counters
            .contains("Right RF at 80 ms (sample 3) level unavailable (raw 254)")
    );
    assert!(link_report(&bytes[..bytes.len() - 1]).is_none());
    bytes[188] = 2;
    assert!(link_report(&bytes).is_none());
    bytes[188] = 3;
    bytes[176] = 0;
    assert!(link_report(&bytes).is_none());
    bytes.truncate(176);
    bytes[0] = 1;
    assert!(link_report(&bytes).is_none());
}
