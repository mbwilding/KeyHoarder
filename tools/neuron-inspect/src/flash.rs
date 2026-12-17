#![forbid(unsafe_code)]

#[cfg(test)]
mod flash_tests;
mod rehearsal;
mod transport;

use neuron_inspect::{
    APP, LIMIT, RF, Result, build_image,
    layout::{self, PAGE},
};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

const USAGE: &str = "cargo flash-neuron <release.hex> <radio.hex> [--elf <application.elf>] [--combined] [--write <port> <sha256> <mbr-word.bin> [uicr-word.bin]]
Defaults to an offline application plan. --combined includes the RF host.
Experimental. Do not write until bootloader erase behaviour and recovery are verified.";

struct Plan<'a> {
    start: usize,
    data: &'a [u8],
    erase_end: usize,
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
        Ok(Self {
            start,
            data,
            erase_end: (start + data.len()).next_multiple_of(PAGE),
        })
    }

    fn digest(&self) -> String {
        format!("{:x}", Sha256::digest(self.data))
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
    fn timeout(&mut self, duration: Duration) -> Result<()>;
}

impl Link for dyn serialport::SerialPort {
    fn timeout(&mut self, duration: Duration) -> Result<()> {
        self.set_timeout(duration)?;
        Ok(())
    }
}

fn command(port: &mut (impl Link + ?Sized), request: &str, seconds: u64) -> Result<()> {
    port.timeout(Duration::from_secs(seconds))?;
    port.write_all(request.as_bytes())?;
    port.flush()?;
    let mut reply = [0; 16];
    let count = port
        .read(&mut reply)
        .map_err(|e| format!("response to {request} failed: {e}"))?;
    if &reply[..count] != b"A" {
        return Err(format!("unexpected acknowledgement for {request}").into());
    }
    Ok(())
}

fn program(port: &mut (impl Link + ?Sized), plan: &Plan<'_>) -> Result<()> {
    let length = plan.erase_end - plan.start;
    command(port, &format!("E{:08x},{length:08x}#", plan.start), 20)?;
    for (index, block) in plan.data.chunks(PAGE).enumerate() {
        let address = plan.start + index * PAGE;
        let size = block.len();
        command(port, &format!("U{size:08x}#"), 1)?;
        for part in block.chunks(200) {
            port.write_all(part)?;
        }
        command(port, &format!("W{address:08x},{size:08x}#"), 1)?;
    }
    std::thread::sleep(Duration::from_millis(300));
    port.write_all(b"S#")?;
    port.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() || (args.len() == 1 && args[0] == "--help") {
        println!("{USAGE}");
        return Ok(());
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
    let image = build_image(
        &fs::read_to_string(release)?,
        &fs::read_to_string(radio)?,
        elf.as_deref(),
    )?;
    let start = if combined { RF } else { APP };
    let plan = Plan::new(start, &image[start - RF..])?;
    println!(
        "Selected {} bytes at {start:#07x}..{:#07x}, SHA256 {}",
        plan.data.len(),
        start + plan.data.len(),
        plan.digest()
    );
    println!(
        "Requested erase {start:#07x}..{:#07x} ({} pages)",
        plan.erase_end,
        (plan.erase_end - start) / PAGE
    );
    if rest.is_empty() {
        rehearsal::rehearse(&plan)?;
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
    let mut port = transport::open(path.to_str().ok_or(USAGE)?)?;
    if port.bytes_to_read()? != 0 {
        return Err("unexpected pending bootloader data".into());
    }
    program(port.as_mut(), &plan)
        .map_err(|e| format!("update interrupted, flash may be incomplete: {e}"))?;
    println!("Write requests acknowledged and start requested. No readback or boot verification.");
    Ok(())
}
