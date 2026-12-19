//! The CDC OUT DMA probe, formerly `fixtures/defy-usb/dma.sh`. Builds a scratch copy of the committed
//! tree with a patched private embassy-nrf and analyses the instruction trace.

use crate::{
    Result,
    harness::{
        Guest, Load, TARGET, append_after, cargo, copy_tree, edit, registry_crate, section, sed,
    },
};
use std::{
    ffi::OsStr,
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub fn run(root: &Path, polls: &str, first: &str) -> Result<()> {
    if !matches!(polls, "8" | "64") || !matches!(first, "1" | "2") {
        return Err("dma takes --polls 8|64 and --first-socket 1|2".into());
    }
    cargo(
        root,
        &[
            "build",
            "--release",
            "-p",
            "neuron-inspect",
            "--example",
            "focus-trace",
        ],
        &[],
    )?;
    let dir = root.join(format!("target/scratch/dma-{polls}-{first}"));
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    println!("{}", dir.strip_prefix(root)?.display());
    let archive = Command::new("git")
        .current_dir(root)
        .args(["archive", "HEAD"])
        .stdout(Stdio::piped())
        .spawn()?;
    let status = Command::new("tar")
        .current_dir(&dir)
        .arg("-x")
        .stdin(archive.stdout.unwrap())
        .status()?;
    if !status.success() {
        return Err("could not export HEAD".into());
    }
    copy_tree(&registry_crate("embassy-nrf-0.11.0")?, &dir.join("private"))?;
    let manifest = dir.join("Cargo.toml");
    let mut text = fs::read_to_string(&manifest)?;
    text.push_str("\n[patch.crates-io]\nembassy-nrf = { path = \"private\" }\n");
    fs::write(&manifest, text)?;
    let usb = dir.join("private/src/usb/mod.rs");
    let fixtures = root.join("tools/xtask/patches/embassy-nrf-usb");
    edit(&usb, |t| {
        let t = sed(t, "let regs = T::regs();", "let regs = probe_regs();", None)?;
        let t = sed(
            &t,
            "regs.tasks_startepout(i).write_value(1);",
            "regs.tasks_startepout(i).write_value(1); complete_packet(regs, i, buf);",
            None,
        )?;
        Ok(t + &fs::read_to_string(fixtures.join("out.rs"))?)
    })?;
    let examples = dir.join("keyboards/dygma/defy/neuron-wireless/examples");
    edit(&examples.join("focus-replay.rs"), |t| {
        sed(
            t,
            "fn main() -> ! {",
            "fn main() -> ! { embassy_nrf::usb::probe_start();",
            None,
        )
    })?;
    edit(&examples.join("spis-replay/usb.rs"), |t| {
        sed(
            t,
            "buf[..n].copy_from_slice(&input[..n]);",
            "embassy_nrf::usb::probe_read(&input[..n], buf).await;",
            None,
        )
    })?;
    edit(&examples.join("focus-replay/typing.rs"), |t| {
        let t = append_after(
            t,
            "let before = traffic.replies.get();",
            "            embassy_nrf::usb::schedule_pair(input.starts_with(b\"superkeys.map \"), step, skip);",
        )?;
        sed(
            &t,
            "inject();",
            "inject(); if embassy_nrf::usb::delayed_pair() { return; }",
            Some("fn complete_pair()"),
        )
    })?;
    edit(&usb, |t| {
        let t = sed(
            t,
            "while regs.events_endepout(i).read() == 0 {}",
            "let mut count = 0; while regs.events_endepout(i).read() == 0 { count += 1; wait_step(regs, i, count); }",
            None,
        )?;
        let t = sed(
            &t,
            "r.events_endepout(i).write_value(1);",
            "if !delayed_pair() { r.events_endepout(i).write_value(1); }",
            Some("fn complete_packet("),
        )?;
        Ok(t + &fs::read_to_string(fixtures.join("delay.rs"))?)
    })?;
    let env: [(&str, &OsStr); 3] = [
        ("DEFY_SUPERKEY_PHASES", OsStr::new("1")),
        ("DMA_POLLS", OsStr::new(polls)),
        ("FIRST_SOCKET", OsStr::new(first)),
    ];
    let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&dir)
        .envs(env)
        .env("CARGO_NET_OFFLINE", "true")
        .args([
            "build",
            "--offline",
            "--release",
            "-p",
            "dygma-neuron-wireless",
            "--target",
            TARGET,
            "--features",
            "device",
            "--example",
            "focus-replay",
        ])
        .status()?;
    if !status.success() {
        return Err("scratch build failed".into());
    }
    let elf = dir
        .join("target")
        .join(TARGET)
        .join("release/examples/focus-replay");
    let vectors = dir.join("vectors.bin");
    fs::write(&vectors, section(&elf, ".vector_table")?)?;
    let report = fs::File::create(dir.join("dma.txt"))?;
    let mut analyser = Command::new(root.join("target/release/examples/focus-trace"));
    analyser.args(["--dma", polls, first]).stdout(report);
    Guest {
        machine: "mps2-an386",
        kernel: &elf,
        loads: vec![Load::File(&vectors, 0)],
        extra: [
            "-accel",
            "tcg,one-insn-per-tb=on",
            "-d",
            "exec,nochain",
            "-D",
            "/dev/stdout",
        ]
        .map(String::from)
        .to_vec(),
        timeout: Duration::from_secs(300),
        semihosting: false,
    }
    .run_into(Some(&mut analyser))?;
    Ok(())
}
