#![forbid(unsafe_code)]

#[cfg(test)]
mod flash_tests;
mod rehearsal;
mod transport;

use neuron_inspect::{
    APP, LIMIT, RF, Result, build_image,
    layout::{self, PAGE},
    sha256_hex,
};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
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
        if data.len().is_multiple_of(PAGE) {
            return Err("historical N2 writes one extra word beyond a page aligned image, outside the requested erase".into());
        }
        Ok(Self {
            start,
            data,
            erase_end: (start + data.len()).next_multiple_of(PAGE),
        })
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
            return Err("unexpected pending bootloader data".into());
        }
        Ok(())
    }
}

fn command(port: &mut (impl Link + ?Sized), request: &str, seconds: u64) -> Result<()> {
    let budget = Duration::from_secs(seconds);
    port.ensure_idle()?;
    port.timeout(budget)?;
    port.write_all(request.as_bytes())?;
    port.flush()?;
    let deadline = Instant::now() + budget;
    let mut reply = [0; 6];
    let mut used = 0;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!("response to {request} timed out").into());
        }
        port.timeout(remaining)?;
        let count = port
            .read(&mut reply[used..])
            .map_err(|e| format!("response to {request} failed: {e}"))?;
        if count == 0 || Instant::now() >= deadline {
            return Err(format!("missing or late acknowledgement for {request}").into());
        }
        used += count;
        match &reply[..used] {
            b"ACK\r\n" => return port.ensure_idle(),
            b"ERR\r\n" => return Err(format!("bootloader rejected {request}").into()),
            prefix if b"ACK\r\n".starts_with(prefix) || b"ERR\r\n".starts_with(prefix) => {}
            _ => return Err(format!("unexpected acknowledgement for {request}").into()),
        }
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
    command(port, "S#", 1).map_err(|e| {
        format!("All writes acknowledged. Start unconfirmed ({e}). Check USB enumeration before considering a retry.").into()
    })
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
    println!(
        "Requested erase {start:#07x}..{:#07x} ({} pages)",
        plan.erase_end,
        (plan.erase_end - start) / PAGE
    );
    println!(
        "Historical N2 also programmes the existing word after each aligned chunk. Final exclusive bound {:#07x}.",
        start + plan.data.len() + 4
    );
    if rest.is_empty() {
        rehearsal::rehearse(&plan)?;
        if elf.is_some() {
            let stock = build_image(&release, &radio, None)?;
            rehearsal::rollback(&stock, &plan)?;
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
    let mut port = transport::open(path.to_str().ok_or(USAGE)?)?;
    program(port.as_mut(), &plan).map_err(|e| format!("Update unverified. {e}"))?;
    println!("Write and start requests acknowledged. No readback or boot verification.");
    Ok(())
}
