//! Loader entry from stock 2.6.0 firmware over its CDC text protocol. The Rust firmware enters
//! the loader over the HID configuration interface instead (`--enter-bootloader` without `stock`).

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
const CONFIRM: &str = "--confirm-settings-erase";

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

fn identify(port: &mut (impl Link + ?Sized)) -> Result<()> {
    if query(port, b"hardware.version\n")? != "Defy-wireless" {
        return Err("expected a wireless Defy".into());
    }
    if query(port, b"version\n")? != "v2.6.0" || query(port, b"hardware.firmware\n")? != "v2.2.1" {
        return Err("unexpected Defy firmware version".into());
    }
    Ok(())
}

pub(super) fn parse(args: &[OsString]) -> Result<Option<&str>> {
    let [mode, target, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if mode != "--enter-bootloader" || target != "stock" {
        return Err(USAGE.into());
    }
    match rest {
        [] => Ok(None),
        [flag, path, ack] if flag == "--port" && ack == CONFIRM => {
            let path = path.to_str().ok_or(USAGE)?;
            if path.is_empty() || path.starts_with('-') {
                return Err(USAGE.into());
            }
            Ok(Some(path))
        }
        _ => Err(USAGE.into()),
    }
}

fn prepare(port: &mut (impl Link + ?Sized)) -> Result<()> {
    identify(port)?;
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

pub(super) fn enter(port: &mut (impl Link + ?Sized), observe: impl FnOnce() -> bool) -> Result<()> {
    prepare(port)?;
    let result = send(port, b"upgrade.neuron\n");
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
    let path = parse(args)?;
    println!(
        "Stock 2.6.0. Check product and versions, upgrade.start, poll upgrade.isReady, then upgrade.neuron. Both halves reset. Settings can be erased even without a key press."
    );
    let Some(path) = path else {
        println!("Offline entry preview. No device access.");
        return Ok(());
    };
    let watch = Watch::application(path, Profile::Stock)?;
    let mut port = transport::application(path)?;
    if Watch::application(path, Profile::Stock)? != watch {
        return Err("application changed while opening its port".into());
    }
    port.settle();
    enter(port.as_mut(), || watch.wait_for_loader())?;
    println!("N2 USB 35ef:0013 and CDC observed on the original port. No loader commands sent.");
    Ok(())
}
