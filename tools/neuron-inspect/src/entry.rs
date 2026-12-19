use super::{
    Link, Result, USAGE,
    enumeration::{Profile, Watch},
    focus::{RUST_VERSION, identify, query, reply, send},
    transport,
};
use std::{
    ffi::OsString,
    time::{Duration, Instant},
};

const POLLS: usize = 100;

pub(super) fn parse(args: &[OsString]) -> Result<(Profile, Option<&str>)> {
    let [mode, target, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if mode != "--enter-bootloader" {
        return Err(USAGE.into());
    }
    let (profile, confirm) = match target.to_str() {
        Some("stock") => (Profile::Stock, "--confirm-settings-erase"),
        Some("rust" | "rust-key") => (Profile::Embassy, "--confirm-request-page"),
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

fn prepare(
    port: &mut (impl Link + ?Sized),
    profile: Profile,
    keyed: bool,
) -> Result<&'static [u8]> {
    identify(port, profile)?;
    match profile {
        Profile::Stock => {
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
        Profile::Embassy if keyed => {
            if query(port, b"bootloader.reboot\n")? != "key-required"
                || query(port, b"bootloader.reboot arm\n")? != "waiting"
            {
                return Err("key confirmation unavailable. Check the firmware and release the top left key.".into());
            }
            eprintln!("Tap the physical top left key on the left half within 30 seconds.");
            let deadline = Instant::now() + Duration::from_secs(30);
            for _ in 0..POLLS {
                if Instant::now() >= deadline {
                    break;
                }
                match query(port, b"bootloader.reboot\n")?.as_str() {
                    "waiting" => port.settle(),
                    "confirmed" if Instant::now() < deadline => {
                        return Ok(b"bootloader.reboot confirm\n");
                    }
                    _ => {
                        return Err(
                            "key confirmation cancelled or expired. No reboot requested.".into(),
                        );
                    }
                }
            }
            Err("key confirmation timed out. No reboot requested.".into())
        }
        Profile::Embassy => {
            if query(port, b"bootloader.reboot\n")? != "ready" {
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
    keyed: bool,
    observe: impl FnOnce() -> bool,
) -> Result<()> {
    let line = prepare(port, profile, keyed)?;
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
    let keyed = args[1] == "rust-key";
    match profile {
        Profile::Stock => println!(
            "Stock 2.6.0. Check product and versions, upgrade.start, poll upgrade.isReady, then upgrade.neuron. Both halves reset. Settings can be erased even without a key press."
        ),
        Profile::Embassy if keyed => println!(
            "Rust {RUST_VERSION}. Require a fresh physical top left press after arming. No fallback to direct entry. The final flash page can be erased and rewritten."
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
    enter(port.as_mut(), profile, keyed, || watch.wait_for_loader())?;
    println!("N2 USB 35ef:0013 and CDC observed on the original port. No loader commands sent.");
    Ok(())
}
