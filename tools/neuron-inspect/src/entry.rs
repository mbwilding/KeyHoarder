use super::{
    Link, Result, USAGE,
    enumeration::{Profile, Watch},
    transport,
};
use std::{
    ffi::OsString,
    time::{Duration, Instant},
};

const END: &[u8] = b"\r\n.\r\n";
const POLLS: usize = 100;
const RUST_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype");

pub(super) fn parse(args: &[OsString]) -> Result<(Profile, Option<&str>)> {
    let [mode, target, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if mode != "--enter-bootloader" {
        return Err(USAGE.into());
    }
    let (profile, confirm) = match target.to_str() {
        Some("stock") => (Profile::Stock, "--confirm-settings-erase"),
        Some("rust") => (Profile::Embassy, "--confirm-request-page"),
        _ => return Err(USAGE.into()),
    };
    let path = match rest {
        [] => None,
        [flag, path, ack] if flag == "--port" && ack == confirm => {
            let path = path.to_str().ok_or(USAGE)?;
            if path.is_empty() || path.starts_with('-') {
                return Err(USAGE.into());
            }
            Some(path)
        }
        _ => return Err(USAGE.into()),
    };
    Ok((profile, path))
}

fn send(port: &mut (impl Link + ?Sized), line: &[u8]) -> Result<()> {
    port.ensure_idle()?;
    port.timeout(Duration::from_secs(2))?;
    port.write_all(line)?;
    port.flush()?;
    Ok(())
}

fn reply(port: &mut (impl Link + ?Sized), budget: Duration) -> Result<String> {
    let deadline = Instant::now() + budget;
    let mut buffer = [0; 64];
    let mut used = 0;
    loop {
        port.timeout(
            deadline
                .checked_duration_since(Instant::now())
                .ok_or("late Focus reply")?,
        )?;
        let n = port.read(&mut buffer[used..])?;
        if n == 0 || Instant::now() >= deadline {
            return Err("missing or late Focus reply".into());
        }
        used += n;
        if let Some(value) = buffer[..used].strip_suffix(END) {
            if !value.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
                return Err("invalid Focus framing".into());
            }
            port.ensure_idle()?;
            return Ok(std::str::from_utf8(value)?.trim_end_matches(' ').to_owned());
        }
        if used == buffer.len() {
            return Err("oversized Focus reply".into());
        }
    }
}

fn query(port: &mut (impl Link + ?Sized), line: &[u8]) -> Result<String> {
    send(port, line)?;
    reply(port, Duration::from_secs(2))
}

fn prepare(port: &mut (impl Link + ?Sized), profile: Profile) -> Result<&'static [u8]> {
    if query(port, b"hardware.version\n")? != "Defy-wireless" {
        return Err("expected a wireless Defy".into());
    }
    match profile {
        Profile::Stock => {
            if query(port, b"version\n")? != "v2.6.0"
                || query(port, b"hardware.firmware\n")? != "v2.2.1"
            {
                return Err("stock entry requires package 2.6.0 and Neuron 2.2.1".into());
            }
            send(port, b"upgrade.start\n")?;
            if !reply(port, Duration::from_secs(10))?.is_empty() {
                return Err("unexpected stock activation reply".into());
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            for i in 0..POLLS {
                if Instant::now() >= deadline {
                    break;
                }
                let ready = query(port, b"upgrade.isReady\n")?;
                if Instant::now() >= deadline {
                    break;
                }
                match ready.as_str() {
                    "true" => return Ok(b"upgrade.neuron\n"),
                    "false" => {
                        if i == 0 {
                            eprintln!("Press the top left key on the left half now.");
                        }
                        port.settle();
                    }
                    _ => return Err("invalid stock readiness reply".into()),
                }
            }
            Err("stock activation timed out. No reboot requested. Half reset or upgrade mode may persist.".into())
        }
        Profile::Embassy => {
            if query(port, b"version\n")? != RUST_VERSION
                || query(port, b"bootloader.reboot\n")? != "ready"
            {
                return Err(
                    "Rust firmware version or guarded reboot capability unavailable".into(),
                );
            }
            Ok(b"bootloader.reboot confirm\n")
        }
    }
}

pub(super) fn enter(
    port: &mut (impl Link + ?Sized),
    profile: Profile,
    observe: impl FnOnce() -> bool,
) -> Result<()> {
    let line = prepare(port, profile)?;
    let result = send(port, line).and_then(|()| {
        if profile == Profile::Embassy && !reply(port, Duration::from_secs(2))?.is_empty() {
            return Err("Rust reboot request rejected".into());
        }
        Ok(())
    });
    let seen = observe();
    if let Err(error) = result {
        return Err(format!(
            "Entry request unconfirmed ({error}). Same port N2 observed: {seen}. No retry."
        )
        .into());
    }
    if !seen {
        return Err("N2 enumeration unconfirmed. Do not repeat automatically.".into());
    }
    Ok(())
}

pub fn run(args: &[OsString]) -> Result<()> {
    let (profile, path) = parse(args)?;
    match profile {
        Profile::Stock => println!(
            "Stock 2.6.0. Check product and versions, upgrade.start, poll upgrade.isReady, then upgrade.neuron. Both halves reset. Settings can be erased even without a key press."
        ),
        Profile::Embassy => println!(
            "Rust {RUST_VERSION}. Check product, version and bootloader.reboot readiness, then request a guarded reboot. The final flash page can be erased and rewritten."
        ),
    }
    let Some(path) = path else {
        println!("Offline entry preview. No device access.");
        return Ok(());
    };
    let watch = Watch::application(path, profile)?;
    let mut port = transport::application(path)?;
    if Watch::application(path, profile)? != watch {
        return Err("application changed while opening its port".into());
    }
    port.settle();
    enter(port.as_mut(), profile, || watch.wait_for_loader())?;
    println!("N2 USB 35ef:0013 and CDC observed on the original port. No loader commands sent.");
    Ok(())
}
