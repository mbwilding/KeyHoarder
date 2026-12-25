#![forbid(unsafe_code)]

mod entry;
mod enumeration;
#[cfg(test)]
mod flash_tests;
mod guarded;
mod hid;
mod identify;
mod rehearsal;
mod transport;
mod usb;

use neuron_inspect::{
    APP, LIMIT, RF, Result, build_image, crc32,
    layout::{self, PAGE},
    sha256_hex,
};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

const KEY_WINDOW: Duration = Duration::from_secs(30);

fn confirmation_prompt() -> String {
    format!(
        "{} You have {} seconds.",
        keyboards::DYGMA_DEFY.flash_instructions,
        KEY_WINDOW.as_secs()
    )
}

const USAGE: &str = "cargo flash-neuron <release.hex> <radio.hex> [--elf <application.elf>] [--combined] [--write <port> <sha256> <mbr-word.bin> [uicr-word.bin]]
cargo flash-neuron --check-stock-crc <release.hex> <radio.hex> [--port <bootloader-port>]
cargo flash-neuron --guarded-paged <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <recovery-sha256>]
cargo flash-neuron --guarded-dock-config <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-ble-update <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-ble-config <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-battery-trace <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-battery-return <release.hex> <radio.hex> <prior.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-dock-return <release.hex> <radio.hex> <prior.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-ble-return <release.hex> <radio.hex> <prior.elf> [--write <bootloader-port> <sha256>]
cargo flash-neuron --guarded-paged-dock <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <recovery-sha256>]
cargo flash-neuron --guarded-paged-return <release.hex> <radio.hex> <prior.elf> [--write <bootloader-port> <prior-sha256>]
cargo flash-neuron --guarded-paged-dock-return <release.hex> <radio.hex> <prior.elf> [--write <bootloader-port> <prior-sha256>]
cargo flash-neuron --guarded-kh-survey <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <survey-sha256>]
cargo flash-neuron --guarded-kh-return <release.hex> <radio.hex> <prior.elf> [--write <bootloader-port> <prior-sha256>]
cargo flash-neuron --guarded-pairing-survey <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <survey-sha256>]
cargo flash-neuron --guarded-trial <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <trial-sha256>]
cargo flash-neuron --guarded-settings <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <settings-sha256>]
cargo flash-neuron --guarded-persistence <release.hex> <radio.hex> <candidate.elf> <review.pin> [--write <bootloader-port> <persistence-sha256>]
cargo flash-neuron --guarded-reinstall <release.hex> <radio.hex> <candidate.elf> <review.pin> [--write <bootloader-port> <persistence-sha256>]
cargo flash-neuron --guarded-upgrade <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <upgrade-sha256>]
cargo flash-neuron --guarded-capture-install <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <capture-install-sha256>]
cargo flash-neuron --guarded-capture-return <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <capture-return-sha256>]
cargo flash-neuron --guarded-recovery-install <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <recovery-sha256>]
cargo flash-neuron --guarded-recovery-return <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <hid-sha256>]
cargo flash-neuron --guarded-radio-trial <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <trial-sha256>]
cargo flash-neuron --guarded-radio-return <release.hex> <radio.hex> <wired.elf> [--write <bootloader-port> <wired-sha256>]
cargo flash-neuron --guarded-recovery-update <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <recovery-sha256>]
cargo flash-neuron --guarded-recovery-undo <release.hex> <radio.hex> <candidate.elf> [--write <bootloader-port> <previous-sha256>]
cargo flash-neuron --guarded-dock-stock <release.hex> <radio.hex> [--write <bootloader-port> <stock-sha256>]
cargo flash-neuron --guarded-ble-stock <release.hex> <radio.hex> [--write <bootloader-port> <stock-sha256>]
cargo flash-neuron --guarded-rollback <release.hex> <radio.hex> [--write <bootloader-port> <stock-sha256>]
cargo flash-neuron --guarded-start <release.hex> <radio.hex> [--port <bootloader-port>]
Guarded modes preview offline by default. The persistence pin must hold the privately reviewed application SHA256.
cargo flash-neuron --enter-bootloader stock [--port <application-port> --confirm-settings-erase]
Entry previews offline. Stock resets both halves, can erase settings and can change flash.
The Rust firmware enters the loader with --enter-bootloader and no target.
cargo flash-neuron --identify-crc [--port <bootloader-port>]
cargo flash-neuron --identify-s140 [--port <bootloader-port>]
Identification previews four fixed comparisons offline unless --port is supplied.
Defaults to an offline application plan. --combined includes the RF host.
With --elf, append --rehearse-return to simulate clearing the larger of the two images. Offline only.
Experimental. Do not write until bootloader erase behaviour and recovery are verified.";

struct Plan<'a> {
    start: usize,
    data: &'a [u8],
    erase_end: usize,
    crc: u32,
}

impl<'a> Plan<'a> {
    fn new(start: usize, data: &'a [u8]) -> Result<Self> {
        if !matches!(start, APP | RF)
            || data.is_empty()
            || !data.len().is_multiple_of(4)
            || data.len() > LIMIT - start
            || start + data.len() <= APP
        {
            return Err("invalid application length or flash range".into());
        }
        if data.len().is_multiple_of(PAGE) {
            return Err("historical N2 writes one extra word beyond a page aligned image, outside the requested erase".into());
        }
        Ok(Self {
            start,
            data,
            crc: crc32(data),
            erase_end: (start + data.len()).next_multiple_of(PAGE),
        })
    }

    fn crc_request(&self) -> String {
        format!(
            "C{:08x},{:08x},{:08x}#",
            self.start,
            self.data.len(),
            self.crc
        )
    }

    fn restoring_from(mut self, installed: &Plan<'_>) -> Result<Self> {
        if self.start != installed.start
            || installed.erase_end
                != (installed.start + installed.data.len()).next_multiple_of(PAGE)
        {
            return Err("unexpected installed image range".into());
        }
        self.erase_end = self.erase_end.max(installed.erase_end);
        Ok(self)
    }

    fn digest(&self) -> String {
        sha256_hex(self.data)
    }

    fn authorise(&self, digest: &str, base: usize) -> Result<()> {
        if digest != self.digest() {
            return Err("selected bytes differ from the reviewed SHA256".into());
        }
        if !matches!(base, 0x75000 | 0x77000) || self.erase_end > base - 7 * PAGE {
            return Err("unreviewed layout or erase overlaps reserved pages".into());
        }
        Ok(())
    }
}

trait Link: Read + Write {
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(300));
    }
    fn timeout(&mut self, duration: Duration) -> Result<()>;
    fn ensure_idle(&self) -> Result<()>;
}

impl Link for dyn serialport::SerialPort {
    fn timeout(&mut self, duration: Duration) -> Result<()> {
        self.set_timeout(duration)?;
        Ok(())
    }

    fn ensure_idle(&self) -> Result<()> {
        if self.bytes_to_read()? != 0 {
            return Err("unexpected pending serial data".into());
        }
        Ok(())
    }
}

#[derive(Debug)]
struct LostStart(String);

impl std::fmt::Display for LostStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Writes and CRC32 acknowledged. Start unconfirmed ({}).",
            self.0
        )
    }
}
impl std::error::Error for LostStart {}

fn missing(
    request: &str,
    partial: &[u8],
    reason: impl Into<Box<dyn std::error::Error>>,
) -> Box<dyn std::error::Error> {
    let reason = reason.into();
    if request == "S#" && partial.len() < 5 && b"ACK\r\n".starts_with(partial) {
        Box::new(LostStart(reason.to_string()))
    } else {
        reason
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Ack,
    Err,
}

fn exchange(port: &mut (impl Link + ?Sized), request: &str, seconds: u64) -> Result<Reply> {
    let budget = Duration::from_secs(seconds);
    port.ensure_idle()?;
    port.timeout(budget)?;
    port.write_all(request.as_bytes())?;
    port.flush().map_err(|e| missing(request, &[], e))?;
    let deadline = Instant::now() + budget;
    let mut reply = [0; 6];
    let mut used = 0;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(missing(request, &reply[..used], "timeout"));
        }
        port.timeout(remaining)
            .map_err(|e| missing(request, &reply[..used], e))?;
        let count = port
            .read(&mut reply[used..])
            .map_err(|e| missing(request, &reply[..used], e))?;
        if count == 0 || Instant::now() >= deadline {
            return Err(missing(
                request,
                &reply[..used + count],
                "missing or late reply",
            ));
        }
        used += count;
        match &reply[..used] {
            frame @ (b"ACK\r\n" | b"ERR\r\n") => {
                port.ensure_idle()?;
                return Ok(if frame == b"ACK\r\n" {
                    Reply::Ack
                } else {
                    Reply::Err
                });
            }
            prefix if b"ACK\r\n".starts_with(prefix) || b"ERR\r\n".starts_with(prefix) => {}
            _ => return Err(format!("unexpected acknowledgement for {request}").into()),
        }
    }
}

fn command(port: &mut (impl Link + ?Sized), request: &str, seconds: u64) -> Result<()> {
    match exchange(port, request, seconds)? {
        Reply::Ack => Ok(()),
        Reply::Err => Err(format!("bootloader rejected {request}").into()),
    }
}

fn program(port: &mut (impl Link + ?Sized), plan: &Plan<'_>) -> Result<()> {
    let length = plan.erase_end - plan.start;
    command(port, &format!("E{:08x},{length:08x}#", plan.start), 20)?;
    for (index, block) in plan.data.chunks(PAGE).enumerate() {
        let address = plan.start + index * PAGE;
        let size = block.len();
        command(port, &format!("U{size:08x}#"), 1)?;
        port.timeout(Duration::from_secs(1))?;
        for part in block.chunks(200) {
            port.write_all(part)?;
        }
        command(port, &format!("W{address:08x},{size:08x}#"), 1)?;
    }
    port.settle();
    command(port, &plan.crc_request(), 2)
        .map_err(|e| format!("CRC32 verification failed ({e}). Start was not sent."))?;
    command(port, "S#", 1).map_err(|e| {
        if e.is::<LostStart>() {
            e
        } else {
            format!("Writes and CRC32 acknowledged. Start unconfirmed ({e}).").into()
        }
    })
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--guarded-start") {
        return guarded::start(&args);
    }
    if args.iter().any(|arg| arg == "--check-stock-crc") {
        return guarded::check_stock(&args);
    }
    if args.iter().any(|arg| {
        arg == "--guarded-trial"
            || arg == "--guarded-paged"
            || arg == "--guarded-dock-config"
            || arg == "--guarded-ble-update"
            || arg == "--guarded-ble-config"
            || arg == "--guarded-battery-trace"
            || arg == "--guarded-battery-return"
            || arg == "--guarded-dock-return"
            || arg == "--guarded-ble-return"
            || arg == "--guarded-paged-dock"
            || arg == "--guarded-paged-return"
            || arg == "--guarded-paged-dock-return"
            || arg == "--guarded-kh-survey"
            || arg == "--guarded-kh-return"
            || arg == "--guarded-pairing-survey"
            || arg == "--guarded-settings"
            || arg == "--guarded-persistence"
            || arg == "--guarded-reinstall"
            || arg == "--guarded-upgrade"
            || arg == "--guarded-capture-install"
            || arg == "--guarded-capture-return"
            || arg == "--guarded-recovery-install"
            || arg == "--guarded-recovery-return"
            || arg == "--guarded-radio-trial"
            || arg == "--guarded-radio-return"
            || arg == "--guarded-recovery-update"
            || arg == "--guarded-recovery-undo"
            || arg == "--guarded-dock-stock"
            || arg == "--guarded-ble-stock"
            || arg == "--guarded-rollback"
    }) {
        return guarded::run(&args);
    }
    if args.is_empty() || (args.len() == 1 && args[0] == "--help") {
        println!("{USAGE}\n{}", hid::USAGE);
        return Ok(());
    }
    let first = args.first().and_then(|a| a.to_str());
    let text = args
        .get(1)
        .is_some_and(|a| a == "stock" || a == "persistence");
    if matches!(
        first,
        Some(
            "--identify"
                | "--update-defy"
                | "--half-loaders"
                | "--battery"
                | "--dock-links"
                | "--watch-dock"
                | "--half-links"
                | "--watch-half-links"
                | "--check-switches"
                | "--check-loader-keys"
                | "--backup"
                | "--restore"
                | "--save"
                | "--radio-status"
                | "--test-rf"
                | "--test-ble"
                | "--test-pair"
                | "--test-devices"
                | "--restart-neuron"
                | "--restart-halves"
                | "--left-recovery"
                | "--right-recovery"
        )
    ) || (first == Some("--enter-bootloader") && !text)
    {
        return hid::run(&args);
    }
    if args.iter().any(|a| a == "--enter-bootloader") {
        return entry::run(&args);
    }
    if args
        .iter()
        .any(|a| a == "--identify-crc" || a == "--identify-s140")
    {
        return identify::run(&args);
    }
    let [release, radio, options @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let mut rest = options;
    let elf = if let [flag, path, tail @ ..] = rest
        && flag == "--elf"
    {
        rest = tail;
        Some(fs::read(path)?)
    } else {
        None
    };
    let combined = rest.first().is_some_and(|v| v == "--combined");
    if combined {
        rest = &rest[1..];
    }
    let release = fs::read_to_string(release)?;
    let radio = fs::read_to_string(radio)?;
    let image = build_image(&release, &radio, elf.as_deref())?;
    let start = if combined { RF } else { APP };
    let plan = Plan::new(start, &image[start - RF..])?;
    println!(
        "Selected {} bytes at {start:#07x}..{:#07x}, SHA256 {}",
        plan.data.len(),
        start + plan.data.len(),
        plan.digest()
    );
    println!("Expected payload CRC32 {:08x}", plan.crc);
    println!(
        "Requested erase {start:#07x}..{:#07x} ({} pages)",
        plan.erase_end,
        (plan.erase_end - start) / PAGE
    );
    println!(
        "Historical N2 also programmes the existing word after each aligned chunk. Final exclusive bound {:#07x}.",
        start + plan.data.len() + 4
    );
    let extended = matches!(rest, [flag] if flag == "--rehearse-return") && elf.is_some();
    if !extended && rest.iter().any(|arg| arg == "--rehearse-return") {
        return Err(USAGE.into());
    }
    if rest.is_empty() || extended {
        rehearsal::rehearse(&plan)?;
        if elf.is_some() {
            let stock = build_image(&release, &radio, None)?;
            rehearsal::check_return(&stock, &plan, extended)?;
        }
        println!(
            "Simulated writes match the selected bytes and erase bounds. No device access. Actual erase behaviour unknown."
        );
        return Ok(());
    }
    let [flag, path, hash, mbr, extra @ ..] = rest else {
        return Err(USAGE.into());
    };
    if flag != "--write" || extra.len() > 1 {
        return Err(USAGE.into());
    }
    let base = layout::report(Path::new(mbr), extra.first().map(Path::new))?;
    plan.authorise(hash.to_str().ok_or(USAGE)?, base)?;
    let path = path.to_str().ok_or(USAGE)?;
    let mut port = transport::open(path)?;
    let watch = enumeration::Watch::capture(path);
    let result = program(port.as_mut(), &plan);
    drop(port);
    check_start(result, || {
        let expected = if elf.is_some() {
            enumeration::Profile::Hid
        } else {
            enumeration::Profile::Stock
        };
        match watch {
            Ok(watch) => watch.report(expected),
            Err(_) => "USB port tracking unavailable. No enumeration confirmed.".into(),
        }
    })?;
    println!(
        "Writes, CRC32 comparison and start acknowledged. No independent readback or boot verification."
    );
    Ok(())
}

fn check_start(result: Result<()>, observe: impl FnOnce() -> String) -> Result<()> {
    match result {
        Err(error) if error.is::<LostStart>() => {
            eprintln!("{error} Checking for application enumeration automatically.");
            let report = observe();
            Err(format!("Start acknowledgement lost. {report} No retry attempted.").into())
        }
        Err(error) => Err(format!("Update unverified. {error}").into()),
        Ok(()) => Ok(()),
    }
}
