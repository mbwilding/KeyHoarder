use super::*;

fn historical_loader(root: &Path, name: &str, destination: &Path) -> Result<()> {
    let source = Command::new("git")
        .current_dir(root)
        .args(["--git-dir=official/boot-audit/firmware-history.git", "show"])
        .arg(format!(
            "acab66fdeed2367979a9b135a3bbebcca73bcc74:Defy/{name}"
        ))
        .output()?;
    if !source.status.success() {
        return Err(format!("missing published loader {name}").into());
    }
    fs::write(destination, source.stdout)?;
    Ok(())
}

pub(super) fn startup(root: &Path, work: &Path) -> Result<()> {
    let loader = work.join("scanner.uf2");
    let radio = work.join("radio.hex");
    historical_loader(root, "ks_bootloader_1.0.0.uf2", &loader)?;
    historical_loader(root, "rf_bootloader_1.0.0.hex", &radio)?;
    let scanner = root.join(RELEASE).with_file_name("keyscanner.bin");
    for (script, first, second) in [
        ("rf_boot.py", radio.as_path(), &scanner),
        ("monitor.py", work, &loader),
    ] {
        let status = Command::new("uv")
            .current_dir(root)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg("run")
            .arg(root.join("firmware/dygma/defy/rp2040/layout").join(script))
            .arg(first)
            .arg(second)
            .status()?;
        if !status.success() {
            return Err(format!("{script} startup replay failed").into());
        }
    }
    for (test, flags) in [
        ("board::tests::usb::arm::paired_arm_scanners", &[][..]),
        (
            "board::tests::usb::arm::sync_timeout_on_arm_scanners",
            &[][..],
        ),
        (
            "board::tests::usb::timed::handshake_bounce",
            &["--features", "timed-replay"][..],
        ),
        (
            "board::tests::usb::timed::handshake_releases",
            &["--features", "timed-replay"][..],
        ),
        (
            "board::tests::usb::timed::continuous_arm_scanners",
            &["--features", "timed-replay"][..],
        ),
        (
            "board::tests::usb::timed::timed_arm_scanners",
            &["--features", "timed-replay"][..],
        ),
    ] {
        let peer = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(root)
            .env("DEFY_SCANNER_WORK", work.canonicalize()?)
            .args(["test", "--locked", "-p", "defy-half", "--lib"])
            .args(flags)
            .args([test, "--", "--exact", "--ignored", "--nocapture"])
            .status()?;
        if !peer.success() {
            return Err(format!("{test} failed").into());
        }
    }
    Ok(())
}

pub(super) fn run(
    trial: &Trial,
    work: &Path,
    floor: u32,
    main_frame: u32,
    monitor: bool,
    dock: bool,
) -> Result<()> {
    let mut wired = pinned(
        &trial.root.join("target/half/defy-bright-lab.bin"),
        "30d1996b1e08a466879da9b14e609022a31ea8ac29d4eb3fe5f042a8bff89c66",
    )?;
    wired.resize(16384, 255);
    fs::write(work.join("scanner.wired"), wired)?;
    copy_tree(&trial.root.join("qemu/scanner"), &work.join("qemu/scanner"))?;
    fs::OpenOptions::new()
        .append(true)
        .open(work.join("firmware/dygma/defy/neuron-wireless/Cargo.toml"))?
        .write_all(
            b"\n[[bin]]\nname=\"scanner-guest\"\npath=\"../../../../qemu/scanner/main.rs\"\n",
        )?;
    trial.build_neuron_for(
        &work.join("target"),
        &[
            "--manifest-path",
            work.join("Cargo.toml")
                .to_str()
                .ok_or("invalid manifest path")?,
            "--features",
            "paged-recovery,first-save",
            "--config",
            RADIO_SIZE,
            "--bin",
            "scanner-guest",
        ],
        "dygma/defy",
    )?;
    let kernel = work
        .join("target")
        .join(TARGET)
        .join("release/scanner-guest");
    let vectors = work.join("scanner.vectors");
    fs::write(&vectors, crate::harness::section(&kernel, ".vector_table")?)?;
    let radio = if dock {
        "scanner.dock"
    } else if monitor {
        "scanner.mixed-budget"
    } else {
        "scanner.rf-budget"
    };
    let wired_image = if monitor {
        "scanner.return"
    } else {
        "scanner.wired"
    };
    let cases = if monitor { 24 } else { 16 };
    for case in 0..cases {
        let text = Guest {
            machine: "mps2-an386",
            kernel: &kernel,
            loads: vec![
                Load::File(&vectors, 0),
                Load::Owned(work.join("scanner.stock"), 0x2004_0000),
                Load::Owned(work.join("scanner.shared-spi"), 0x200c_0000),
                Load::Owned(work.join(radio), 0x200d_0000),
                Load::Owned(work.join(wired_image), 0x200e_0000),
                Load::Word(0x200f_0000, floor),
                Load::Word(0x200f_0004, case),
                Load::Word(0x200f_0008, main_frame),
                Load::Word(0x200f_000c, u32::from(monitor)),
            ],
            extra: vec![],
            timeout: Duration::from_secs(15),
            semihosting: true,
        }
        .run()
        .map_err(|e| format!("scanner recovery case {case}: {e}"))?;
        check(&text, &[Expect::Prefix(&format!("case {case} stack "))])?;
        for line in text.lines().filter(|s| s.starts_with("case ")) {
            println!("{line}");
        }
    }
    if dock {
        let usb = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&trial.root)
            .env("DEFY_DOCK_IMAGE", work.join(radio).canonicalize()?)
            .args([
                "test",
                "--locked",
                "--release",
                "-p",
                "dygma-neuron-wireless",
                "--features",
                "half-recovery",
                "--test",
                "capture",
                "recovery::paged::stock_dock_round_trip_over_usb",
                "--",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .status()?;
        if !usb.success() {
            return Err("stock scanner USB replay failed".into());
        }
    }
    if monitor {
        let cuts = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&trial.root)
            .env("DEFY_SCANNER_WORK", work.canonicalize()?)
            .env("DEFY_SCANNER_PACKAGE", radio)
            .args([
                "test",
                "--locked",
                "--release",
                "-p",
                "defy-half-loader",
                "--features",
                "host,rescue",
                "--test",
                "recovery",
                "mixed_scanner_interruptions",
                "--",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .status()?;
        if !cuts.success() {
            return Err("mixed scanner interruption replay failed".into());
        }
    }
    Ok(())
}
