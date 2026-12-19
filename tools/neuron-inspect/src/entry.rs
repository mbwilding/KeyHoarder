//! Loader entry over the CDC text protocol, from stock 2.6.0 or from the installed Rust persistence
//! build that predates HID configuration. Current Rust firmware enters the loader over HID instead
//! (`--enter-bootloader` without a target).

use super::{
    Link, Result, USAGE,
    enumeration::{Profile, Watch},
    transport,
};
use std::{
    ffi::OsString,
    time::{Duration, Instant},
};

const POLLS: usize = 100;
const END: &[u8] = b"\r\n.\r\n";
/// The version the installed persistence build reports.
const PERSISTENCE: &str = "v0.1.0-rust-prototype";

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
                .ok_or("late stock reply")?,
        )?;
        let n = port.read(&mut buffer[used..])?;
        if n == 0 || Instant::now() >= deadline {
            return Err("missing or late stock reply".into());
        }
        used += n;
        if let Some(value) = buffer[..used].strip_suffix(END) {
            if !value.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
                return Err("invalid stock reply framing".into());
            }
            port.ensure_idle()?;
            return Ok(std::str::from_utf8(value)?.trim_end_matches(' ').to_owned());
        }
        if used == buffer.len() {
            return Err("oversized stock reply".into());
        }
    }
}

fn query(port: &mut (impl Link + ?Sized), line: &[u8]) -> Result<String> {
    send(port, line)?;
    reply(port, Duration::from_secs(2))
}

fn identify(port: &mut (impl Link + ?Sized), profile: Profile) -> Result<()> {
    if query(port, b"hardware.version\n")? != "Defy-wireless" {
        return Err("expected a wireless Defy".into());
    }
    let version = query(port, b"version\n")?;
    match profile {
        Profile::Stock
            if version == "v2.6.0" && query(port, b"hardware.firmware\n")? == "v2.2.1" =>
        {
            Ok(())
        }
        Profile::Embassy if version == PERSISTENCE => Ok(()),
        _ => Err("unexpected Defy firmware version".into()),
    }
}

pub(super) fn parse(args: &[OsString]) -> Result<(Profile, Option<&str>)> {
    let [mode, target, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let (profile, confirm) = match target.to_str() {
        Some("stock") => (Profile::Stock, "--confirm-settings-erase"),
        Some("persistence") => (Profile::Embassy, "--confirm-request-page"),
        _ => return Err(USAGE.into()),
    };
    if mode != "--enter-bootloader" {
        return Err(USAGE.into());
    }
    match rest {
        [] => Ok((profile, None)),
        [flag, path, ack] if flag == "--port" && ack == confirm => {
            let path = path.to_str().ok_or(USAGE)?;
            if path.is_empty() || path.starts_with('-') {
                return Err(USAGE.into());
            }
            Ok((profile, Some(path)))
        }
        _ => Err(USAGE.into()),
    }
}

/// Arms key confirmation in the persistence build and waits for a fresh top left press.
fn prepare_persistence(port: &mut (impl Link + ?Sized)) -> Result<()> {
    identify(port, Profile::Embassy)?;
    if query(port, b"bootloader.reboot\n")? != "key-required"
        || query(port, b"bootloader.reboot arm\n")? != "waiting"
    {
        return Err(
            "key confirmation unavailable. Check the firmware and release the top left key.".into(),
        );
    }
    eprintln!("Tap the physical top left key on the left half within 30 seconds.");
    let deadline = Instant::now() + Duration::from_secs(30);
    for _ in 0..POLLS {
        if Instant::now() >= deadline {
            break;
        }
        match query(port, b"bootloader.reboot\n")?.as_str() {
            "waiting" => port.settle(),
            "confirmed" if Instant::now() < deadline => return Ok(()),
            _ => return Err("key confirmation cancelled or expired. No reboot requested.".into()),
        }
    }
    Err("key confirmation timed out. No reboot requested.".into())
}

fn prepare(port: &mut (impl Link + ?Sized)) -> Result<()> {
    identify(port, Profile::Stock)?;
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
            "true" => return Ok(()),
            "false" => {
                if i == 0 {
                    eprintln!("Press the top left key on the left half now.");
                }
                port.settle();
            }
            _ => return Err("invalid stock readiness reply".into()),
        }
    }
    Err(
        "stock activation timed out. No reboot requested. Half reset or upgrade mode may persist."
            .into(),
    )
}

pub(super) fn enter(
    port: &mut (impl Link + ?Sized),
    profile: Profile,
    observe: impl FnOnce() -> bool,
) -> Result<()> {
    let result = if profile == Profile::Stock {
        prepare(port)?;
        send(port, b"upgrade.neuron\n")
    } else {
        prepare_persistence(port)?;
        send(port, b"bootloader.reboot confirm\n").and_then(|()| {
            if !reply(port, Duration::from_secs(2))?.is_empty() {
                return Err("persistence reboot request rejected".into());
            }
            Ok(())
        })
    };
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
    if profile == Profile::Stock {
        println!(
            "Stock 2.6.0. Check product and versions, upgrade.start, poll upgrade.isReady, then upgrade.neuron. Both halves reset. Settings can be erased even without a key press."
        );
    } else {
        println!(
            "Persistence build {PERSISTENCE}. Require a fresh physical top left press after arming. No fallback to direct entry. The final flash page can be erased and rewritten."
        );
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
