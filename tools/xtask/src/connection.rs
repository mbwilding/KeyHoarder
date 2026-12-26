//! Compares connection, input and lighting behaviour with the stock firmware in QEMU.

use crate::{
    Result,
    harness::{
        Expect, Guest, Load, TARGET, cargo, check, out_dir, section, stock, symbol, thumb_dir,
    },
};
use std::{fs, path::Path, process::Command, time::Duration};

const SUMMARY: [&str; 20] = [
    "layout",
    "color",
    "macros",
    "poll",
    "interrupts",
    "callbacks",
    "selector",
    "radio",
    "peers",
    "channels",
    "pipe",
    "gateway",
    "link",
    "hands",
    "broadcast",
    "battery",
    "hardware",
    "timings",
    "brightness",
    "wired",
];

const EXPECTED: &[Expect<'static>] = &[
    Expect::Line("wired startup matched 16 stock CONNECTED schedules"),
    Expect::Prefix("callbacks matched"),
    Expect::Prefix("interrupts matched 7296"),
    Expect::Prefix("interrupts matched 4096"),
    Expect::Line("layout matched 160 factory words and 2048 layer stacks"),
    Expect::Line("layout matched 90 double edits and cold rebuilds"),
    Expect::Line("color matched 16 palette prefixes"),
    Expect::Line("color matched 890 packed prefixes"),
    Expect::Line("macros checked 120 shortened tables and 14640 playback comparisons"),
    Expect::Line("poll matched 1089 Rust gateway shutdowns"),
    Expect::Line("poll matched 1056 delayed gateway stops and 7168 pipe opens"),
    Expect::Prefix("selector passed"),
    Expect::Prefix("radio passed"),
    Expect::Prefix("peers passed"),
    Expect::Prefix("channels passed"),
    Expect::Prefix("channels verified"),
    Expect::Prefix("pipe drained 5632"),
    Expect::Prefix("pipe drained 6656"),
    Expect::Prefix("pipe passed"),
    Expect::Prefix("gateway passed"),
    Expect::Prefix("hands passed"),
    Expect::Prefix("broadcast passed"),
    Expect::Prefix("brightness matched"),
    Expect::Prefix("battery passed"),
    Expect::Prefix("battery matched"),
    Expect::Prefix("hardware matched both"),
    Expect::Prefix("hardware matched 262144"),
    Expect::Prefix("timings matched 131072"),
    Expect::Prefix("timings matched 786432"),
    Expect::Prefix("timings matched 393216"),
    Expect::Prefix("timings matched 458752"),
    Expect::Prefix("brightness matched 327680"),
    Expect::Prefix("link passed"),
];

fn build(root: &Path, features: &str, out: &Path) -> Result<()> {
    let mut args = vec![
        "build",
        "--profile",
        "guest",
        "--target",
        TARGET,
        "-p",
        "connection-guest",
    ];
    if !features.is_empty() {
        args.extend(["--features", features]);
    }
    cargo(root, &args, &[])?;
    fs::copy(thumb_dir(root).join(TARGET).join("guest/guest"), out)?;
    Ok(())
}

pub fn run(root: &Path) -> Result<()> {
    let out = out_dir(root, "connection")?;
    let image = stock(root)?;
    fs::write(out.join("stock.bin"), &image)?;
    let guest = out.join("guest.elf");
    build(root, "", &guest)?;
    let mut result = Guest {
        machine: "mps2-an386",
        kernel: &guest,
        loads: vec![Load::File(&out.join("stock.bin"), 0x27000)],
        extra: Vec::new(),
        timeout: Duration::from_secs(45),
        semihosting: true,
    }
    .run()?;
    fs::write(out.join("rf.bin"), &image[..28672])?;
    let interrupts = out.join("interrupts.elf");
    build(root, "irq-replay", &interrupts)?;
    result.push_str(
        &Guest {
            machine: "mps2-an511",
            kernel: &interrupts,
            loads: vec![Load::File(&out.join("rf.bin"), 0x27000)],
            extra: Vec::new(),
            timeout: Duration::from_secs(20),
            semihosting: true,
        }
        .run()?,
    );
    fs::write(out.join("result"), &result)?;
    check(&result, EXPECTED)?;
    for line in result.lines() {
        if SUMMARY.iter().any(|p| {
            line.strip_prefix(p)
                .is_some_and(|rest| rest.starts_with(' '))
        }) {
            println!("{line}");
        }
    }
    Ok(())
}

fn icount() -> Vec<String> {
    ["-icount", "shift=3,align=off,sleep=off"]
        .map(String::from)
        .to_vec()
}

/// Runs the RF replay and optionally measures stack use from the CPU trace.
pub fn replay(root: &Path, trace: bool) -> Result<()> {
    let out = out_dir(root, "connection")?;
    cargo(
        root,
        &[
            "build",
            "--release",
            "--target",
            TARGET,
            "-p",
            "replay-guests",
            "--example",
            "rf-replay",
            "--features",
            "rf-replay",
        ],
        &[],
    )?;
    let elf = thumb_dir(root)
        .join(TARGET)
        .join("release/examples/rf-replay");
    let vectors = out.join("replay.bin");
    fs::write(&vectors, section(&elf, ".vector_table")?)?;
    let guest = || Guest {
        machine: "mps2-an386",
        kernel: &elf,
        loads: vec![Load::File(&vectors, 0)],
        extra: Vec::new(),
        timeout: Duration::from_secs(10),
        semihosting: true,
    };
    let mut plain = guest();
    plain.extra = icount();
    let log = plain.run()?;
    fs::write(out.join("replay.log"), &log)?;
    print!("{log}");
    check(&log, &[Expect::Line("replay passed")])?;
    if !trace {
        return Ok(());
    }
    cargo(
        root,
        &[
            "build",
            "--release",
            "-p",
            "neuron-inspect",
            "--example",
            "rf-trace",
        ],
        &[],
    )?;
    let floor = format!("{:x}", symbol(&elf, "_stack_end")?);
    let mut traced = guest();
    traced.extra = ["-d", "cpu,exec,nochain", "-D", "/dev/stdout"]
        .map(String::from)
        .to_vec();
    traced.timeout = Duration::from_secs(600);
    let mut analyser = Command::new(root.join("target/release/examples/rf-trace"));
    analyser.args(["--rf-stack", &floor]);
    let log = traced.run_into(Some(&mut analyser))?;
    fs::write(out.join("replay-stack.log"), &log)?;
    check(&log, &[Expect::Line("replay passed")])
}

/// Checks RF sample queue timing using the QEMU instruction counter.
pub fn samples(root: &Path) -> Result<()> {
    let out = out_dir(root, "connection")?;
    cargo(
        root,
        &[
            "build",
            "--release",
            "--target",
            TARGET,
            "-p",
            "replay-guests",
            "--example",
            "rf-samples",
            "--features",
            "device",
        ],
        &[],
    )?;
    let elf = thumb_dir(root)
        .join(TARGET)
        .join("release/examples/rf-samples");
    let vectors = out.join("samples.bin");
    fs::write(&vectors, section(&elf, ".vector_table")?)?;
    let log = Guest {
        machine: "mps2-an386",
        kernel: &elf,
        loads: vec![Load::File(&vectors, 0)],
        extra: icount(),
        timeout: Duration::from_secs(10),
        semihosting: true,
    }
    .run()?;
    fs::write(out.join("samples.log"), &log)?;
    print!("{log}");
    check(&log, &[Expect::Line("samples passed")])
}
