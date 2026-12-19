use super::{Link, Result, enumeration::Profile};
use std::time::{Duration, Instant};

const END: &[u8] = b"\r\n.\r\n";
pub const RUST_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype");

pub fn send(port: &mut (impl Link + ?Sized), line: &[u8]) -> Result<()> {
    port.ensure_idle()?;
    port.timeout(Duration::from_secs(2))?;
    port.write_all(line)?;
    port.flush()?;
    Ok(())
}

pub fn reply(port: &mut (impl Link + ?Sized), budget: Duration) -> Result<String> {
    read::<64>(port, budget)
}

fn read<const LIMIT: usize>(port: &mut (impl Link + ?Sized), budget: Duration) -> Result<String> {
    let deadline = Instant::now() + budget;
    let mut buffer = [0; LIMIT];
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

pub fn query(port: &mut (impl Link + ?Sized), line: &[u8]) -> Result<String> {
    send(port, line)?;
    reply(port, Duration::from_secs(2))
}

pub fn identify(port: &mut (impl Link + ?Sized), profile: Profile) -> Result<()> {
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
        Profile::Embassy if version == RUST_VERSION => Ok(()),
        _ => Err("unexpected Defy firmware version".into()),
    }
}

pub fn setting(port: &mut (impl Link + ?Sized), name: &str, value: Option<&str>) -> Result<String> {
    let line = match value {
        Some(v) => format!("{name} {v}\n"),
        None => format!("{name}\n"),
    };
    send(port, line.as_bytes())
        .and_then(|()| read::<16384>(port, Duration::from_secs(12)))
        .map_err(|e| format!("Focus transaction failed for {name}: {e}").into())
}
