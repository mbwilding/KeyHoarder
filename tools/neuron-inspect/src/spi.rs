use super::{
    Link, Result, USAGE,
    enumeration::{Profile, Watch},
    focus, transport,
};
use std::ffi::OsString;

pub fn run(args: &[OsString]) -> Result<()> {
    let path = match args {
        [mode] if mode == "--diagnose-spi" => {
            println!(
                "Offline preview. Would check Rust identity and read hardware.spi and both side IDs."
            );
            return Ok(());
        }
        [mode, flag, path] if mode == "--diagnose-spi" && flag == "--port" => path
            .to_str()
            .filter(|p| !p.is_empty() && !p.starts_with('-'))
            .ok_or(USAGE)?,
        _ => return Err(USAGE.into()),
    };
    let watch = Watch::application(path, Profile::Embassy)?;
    let mut port = transport::application(path)?;
    if Watch::application(path, Profile::Embassy)? != watch {
        return Err("application identity changed".into());
    }
    port.settle();
    inspect(port.as_mut())
}

pub(super) fn inspect(port: &mut (impl Link + ?Sized)) -> Result<()> {
    focus::identify(port, Profile::Embassy)?;
    let line = focus::setting(port, "hardware.spi", None)?;
    let values = line
        .split_ascii_whitespace()
        .map(str::parse::<u16>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let [1, source, copy, status, requested, reset, ports @ ..] = values.as_slice() else {
        return Err("missing or unsupported SPI diagnostics".into());
    };
    if ports.len() != 22 || *requested > 1 || *reset > 3 {
        return Err("invalid SPI snapshot".into());
    }
    println!(
        "LFCLK source {source}, copy {copy}, running {}, active source {}, requested {requested}, initial reset mask {reset}",
        status >> 8,
        status & 255
    );
    for (i, words) in ports.as_chunks::<11>().0.iter().enumerate() {
        let [
            arm,
            ends,
            first,
            last,
            overflow,
            rejected,
            side,
            connected,
            expired,
            time,
            state,
        ] = words;
        if *arm > 2 || *side > 2 || *connected > 1 || *state > 31 {
            return Err("invalid SPI socket state".into());
        }
        println!(
            "Socket {} arm {arm}, transfers {ends}, first length {first}, last length {last}, invalid DMA {overflow}, rejected slots {rejected}, first ID {side}, ever connected {connected}, idle timeouts {expired}, last ms modulo 65536 {time}, semaphore {}, ACQUIRED {}, END {}, reset high {}",
            i + 1,
            state & 3,
            state >> 2 & 1,
            state >> 3 & 1,
            state >> 4
        );
    }
    for (name, id) in [("hardware.sideLeft", "1"), ("hardware.sideRight", "2")] {
        let current = focus::setting(port, name, None)?;
        if current != "0" && current != id {
            return Err("invalid wired side ID".into());
        }
        println!("{name} {current}");
    }
    Ok(())
}
