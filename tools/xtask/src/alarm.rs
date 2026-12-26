//! RTC1 alarm, software entry and first save replays, formerly `tools/trial/alarm.sh`. Builds the
//! rearm example in a scratch workspace with the alarm guest spliced in and RAM backed peripherals.

use crate::{
    Result,
    harness::{
        Guest, Load, TARGET, cargo, copy_tree, copy_workspace, edit, pinned, registry_crate,
        scratch, sed, sed_lines,
    },
    trial,
};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

const HAL_LIB_SHA256: &str = "54f010bed52d1d97ac0dcda90d7ef20c0189406b7e2450fd5a177d9fadc67314";
const HAL_TIME_SHA256: &str = "95a7ce41bb14a0b87095388c24e8ab98647090a8ebed553713c9bf261a879e7f";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Legacy,
    Key,
}

fn append(path: &Path, text: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

pub fn run(root: &Path, first_save: bool, entry: Option<Entry>) -> Result<()> {
    let out = scratch(root, "alarm");
    fs::create_dir_all(&out)?;
    for item in fs::read_dir(&out)? {
        let path = item?.path();
        if path.file_name() == Some(OsStr::new("build")) {
            continue;
        }
        if path.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
    }
    let hal = registry_crate("embassy-nrf-0.11.0")?;
    let pac = registry_crate("nrf-pac-0.4.0")?;
    pinned(&hal.join("src/lib.rs"), HAL_LIB_SHA256)?;
    pinned(&hal.join("src/time_driver.rs"), HAL_TIME_SHA256)?;
    copy_workspace(root, &out)?;
    let hal_copy = out.join("embassy-nrf-0.11.0");
    let pac_copy = out.join("nrf-pac-0.4.0");
    copy_tree(&hal, &hal_copy)?;
    copy_tree(&pac, &pac_copy)?;
    append(
        &hal_copy.join("src/lib.rs"),
        "#[doc(hidden)] pub fn alarm_init() { time_driver::init(interrupt::Priority::P6); }\n",
    )?;
    let chip = pac_copy.join("src/chips/nrf52833/pac.rs");
    edit(&chip, |t| {
        let mut t = t.to_owned();
        for (marker, from, to) in [
            ("pub const RTC1:", "4001_1000", "2000_4000"),
            ("pub const P0:", "5000_", "2010_"),
            ("pub const P1:", "5000_", "2010_"),
            ("pub const SPIS1:", "4000_4000", "2000_2000"),
            ("pub const SPIS2:", "4002_3000", "2000_3000"),
            ("pub const CLOCK:", "4000_0000", "2000_6000"),
            ("pub const POWER:", "4000_0000", "2000_7000"),
            ("pub const UICR:", "1000_1000", "2000_8000"),
        ] {
            t = sed_lines(&t, marker, from, to)?;
        }
        Ok(t)
    })?;
    let src = out.join("firmware/dygma/defy/neuron-wireless");
    let guests = out.join("qemu/replay-guests");
    edit(&guests.join("examples/rearm.rs"), |t| {
        let t = crate::harness::append_after(t, "#![no_main]", "mod alarm;")?;
        let mut done = false;
        let replaced: String = t
            .split_inclusive('\n')
            .map(|line| {
                if line.contains("registration::run(config);") {
                    done = true;
                    "        if config < 0x4140 { alarm::run(thread, config & 0x3fff); } registration::run(config);\n"
                        .to_owned()
                } else {
                    line.to_owned()
                }
            })
            .collect();
        if !done {
            return Err("registration anchor not found".into());
        }
        Ok(replaced)
    })?;
    let main = fs::read_to_string(src.join("src/main.rs"))?;
    let start = main
        .find("let bridge = Bridge::new")
        .ok_or("bridge setup not found")?;
    let (setup, split) = main[start..]
        .split_once("let split = async {")
        .ok_or("split task not found")?;
    let closure = split
        .find("let housekeeping =")
        .ok_or("housekeeping block not found")?;
    let (closure, _) = split[closure..]
        .split_once("bridge\n                .run_with_housekeeping(")
        .ok_or("housekeeping call not found")?;
    // The guest has no status LED.
    let closure = closure.replace("led::show(true, events.battery_low());", "");
    if closure.contains("led::") {
        return Err("review the status LED code in the housekeeping task".into());
    }
    let housekeeping = format!("{setup}{closure}");
    let alarm_dir = root.join("qemu/alarm");
    let template = fs::read_to_string(alarm_dir.join("alarm.rs"))?;
    let mut spliced = String::new();
    let mut found = false;
    for line in template.split_inclusive('\n') {
        if line.trim_end() == "    include_housekeeping!();" {
            spliced.push_str(&housekeeping);
            found = true;
        } else {
            spliced.push_str(line);
        }
    }
    if !found {
        return Err("include_housekeeping anchor not found".into());
    }
    let alarm = guests.join("examples/alarm.rs");
    fs::write(&alarm, spliced)?;
    let mut features = String::from("registration-replay,spi-diagnostics,settings-diagnostics");
    let mut cases: Vec<u32> = (0..=41).collect();
    let mut devices: Vec<(PathBuf, u32)> = Vec::new();
    let env: Vec<(&str, OsString)> = Vec::new();
    if first_save || entry.is_some() {
        trial::historical_into(root, &out)?;
        devices.push((out.join("n2.bin"), 0x77000));
        edit(&chip, |t| {
            let t = sed_lines(t, "pub const WDT:", "4001_0000", "2000_b000")?;
            let t = sed_lines(&t, "pub const NVMC:", "4001_e000", "2000_c000")?;
            sed_lines(&t, "pub const USBD:", "4002_7000", "2000_d000")
        })?;
    }
    if let Some(entry) = entry {
        match entry {
            Entry::Legacy => {
                features.push_str(",n2-reboot");
                cases = vec![56, 57];
            }
            Entry::Key => {
                features.push_str(",key-confirm");
                cases = (58..=79).collect();
            }
        }
        let dir = out.clone().into_os_string();
        cargo(
            root,
            &[
                "test",
                "-p",
                "dygma-neuron-wireless",
                "--lib",
                "--",
                "--ignored",
                "--exact",
                "n2::tests::capture_historical_request",
            ],
            &[("TRIAL_DIR", &dir)],
        )?;
        devices.push((out.join("request.bin"), 0x15_0000));
        append(
            &src.join("src/lib.rs"),
            "pub static RESET_SEEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);\n",
        )?;
        edit(&src.join("src/neuron.rs"), |t| {
            sed(
                t,
                "cortex_m::peripheral::SCB::sys_reset();",
                "crate::RESET_SEEN.store(true, core::sync::atomic::Ordering::SeqCst);",
                None,
            )
        })?;
        append(&alarm, &fs::read_to_string(alarm_dir.join("entry.rs"))?)?;
    } else if first_save {
        features.push_str(",first-save");
        cases = (42..=55).collect();
        let fixture = out.join("alarm.fixture");
        let path = fixture.display().to_string();
        cargo(
            root,
            &[
                "run",
                "-p",
                "neuron-inspect",
                "--example",
                "settings-pin",
                "--",
                &path,
            ],
            &[],
        )?;
        devices.push((fixture, 0x15_0000));
        append(&alarm, &fs::read_to_string(alarm_dir.join("save.rs"))?)?;
    }
    build_and_run(root, &out, &features, &cases, &devices, &env)
}

fn build_and_run(
    root: &Path,
    out: &Path,
    features: &str,
    cases: &[u32],
    devices: &[(PathBuf, u32)],
    extra_env: &[(&str, OsString)],
) -> Result<()> {
    let rustflags = OsString::from(format!(
        "-L {} --check-cfg=cfg(feature,values(\"half-recovery\"))",
        root.join("qemu/rearm").display()
    ));
    let mut env: Vec<(&str, &OsStr)> = vec![("RUSTFLAGS", &rustflags)];
    for (k, v) in extra_env {
        env.push((k, v.as_os_str()));
    }
    let manifest = out.join("Cargo.toml").display().to_string();
    let target_dir = out.join("build").display().to_string();
    let paths = format!(
        "paths=['{}','{}']",
        out.join("nrf-pac-0.4.0").display(),
        out.join("embassy-nrf-0.11.0").display()
    );
    cargo(
        root,
        &[
            "build",
            "--manifest-path",
            &manifest,
            "--release",
            "--target",
            TARGET,
            "--target-dir",
            &target_dir,
            "--config",
            &paths,
            "-p",
            "replay-guests",
            "--example",
            "rearm",
            "--features",
            features,
        ],
        &env,
    )?;
    let elf = out
        .join("build")
        .join(TARGET)
        .join("release/examples/rearm");
    let vectors = out.join("vectors.bin");
    fs::write(&vectors, crate::harness::section(&elf, ".vector_table")?)?;
    for &case in cases {
        let mut loads: Vec<Load<'_>> = devices
            .iter()
            .map(|(p, a)| Load::Owned(p.clone(), *a))
            .collect();
        loads.push(Load::Owned(vectors.clone(), 0));
        loads.push(Load::Word(0x2000_1000, 0x4000 + 4 * case + 1));
        let log = Guest {
            machine: "mps2-an386",
            kernel: &elf,
            loads,
            extra: Vec::new(),
            timeout: Duration::from_secs(8),
            semihosting: true,
        }
        .run()?;
        fs::write(out.join(format!("{case}.log")), &log)?;
        let prefix = format!("alarm {case} passed");
        match log.lines().find(|l| l.starts_with(&prefix)) {
            Some(line) => println!("{line}"),
            None => {
                print!("{log}");
                return Err(format!("alarm case {case} failed").into());
            }
        }
    }
    println!("{} cases passed.", cases.len());
    Ok(())
}
