//! The offline trial rehearsal, formerly `tools/trial/{run,loader,historical}.sh` and
//! `tools/trial/bounded/{build,run,rc,rc_cases}.sh`.

use crate::{
    Result,
    harness::{
        Expect, Guest, Load, RELEASE, TARGET, cargo, check, copy_tree, edit, pinned,
        registry_crate, sed_lines, sha256, stock,
    },
    image::flash_image,
};
use object::{Object, ObjectSymbol};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const RADIO: &str =
    "official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex";
const HISTORY: &str = "official/boot-audit/releases/Bootloader_v0.0.11_s140.hex";
const HISTORY_SHA256: &str = "aa8117e2818ca8f5bbcf2972287621440eea54e2bb0dbf9443981a25c2cd76f5";
const STANDALONE: &str = "official/boot-audit/releases/n2_bootloader_1.0.0.hex";
const STANDALONE_SHA256: &str = "3eb6cf6880cd8160e866e967ed353df3675c10d886a69776e726f263d11198a2";
const SDK: &str = "official/NeuronWireless_defy/libraries/SDK/nRF5_SDK_17.1.0_ddde560/components/softdevice/s140/hex/s140_nrf52_7.2.0_softdevice.hex";
const SDK_SHA256: &str = "c52b61a6ceeb58438dbef075abfc5f6812718dda78630b39e82a20829f09c125";
const N2_SHA256: &str = "a7deab65400df52c63804c6ce1b64ebf8c2da602fff8049ab2fbbe3342930496";
const HAL_LIB_SHA256: &str = "54f010bed52d1d97ac0dcda90d7ef20c0189406b7e2450fd5a177d9fadc67314";
const HAL_TIME_SHA256: &str = "95a7ce41bb14a0b87095388c24e8ab98647090a8ebed553713c9bf261a879e7f";
const TRIAL_RC: &str = "90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5";
const TRIAL_SETTINGS: &str = "b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a";
const FORBIDDEN_STARTUP: [&str; 3] = ["78650", "78680", "7ca50"];

#[derive(Default, Clone)]
pub struct Options {
    pub candidate: bool,
    pub historical: bool,
    pub bounded_clocks: bool,
    pub rc_trial: bool,
    pub n2_reboot: bool,
    pub spi_diagnostics: Option<bool>,
    pub settings_diagnostics: bool,
    pub first_save: bool,
    pub review: Option<String>,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Self> {
        let mut o = Self::default();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match *arg {
                "--candidate" => o.candidate = true,
                "--historical" => o.historical = true,
                "--bounded-clocks" => o.bounded_clocks = true,
                "--rc-trial" => o.rc_trial = true,
                "--n2-reboot" => o.n2_reboot = true,
                "--spi-diagnostics" => o.spi_diagnostics = Some(true),
                "--settings-diagnostics" => o.settings_diagnostics = true,
                "--first-save" => o.first_save = true,
                "--review-sha256" => {
                    o.review = Some(
                        iter.next()
                            .ok_or("--review-sha256 needs a digest")?
                            .to_string(),
                    )
                }
                other => return Err(format!("unknown trial option {other}").into()),
            }
        }
        Ok(o)
    }

    fn spi(&self) -> bool {
        self.spi_diagnostics.unwrap_or(self.n2_reboot)
    }
}

fn hex(root: &Path, path: &str, digest: &str) -> Result<Vec<u8>> {
    let text = String::from_utf8(pinned(&root.join(path), digest)?)?;
    ihex_bytes(&text)
}

/// Decodes Intel HEX into bytes from the lowest data address, zero filling gaps like objcopy.
fn ihex_bytes(text: &str) -> Result<Vec<u8>> {
    let mut chunks = Vec::new();
    let mut base = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let raw: Vec<u8> = (1..line.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&line[i..i + 2], 16))
            .collect::<std::result::Result<_, _>>()?;
        let (len, offset, kind) = (
            raw[0] as usize,
            usize::from(u16::from_be_bytes([raw[1], raw[2]])),
            raw[3],
        );
        let data = &raw[4..4 + len];
        match kind {
            0 => chunks.push((base + offset, data.to_vec())),
            1 => break,
            2 => base = usize::from(u16::from_be_bytes([data[0], data[1]])) << 4,
            4 => base = usize::from(u16::from_be_bytes([data[0], data[1]])) << 16,
            _ => {}
        }
    }
    let start = chunks.iter().map(|c| c.0).min().ok_or("empty HEX")?;
    let end = chunks.iter().map(|c| c.0 + c.1.len()).max().unwrap();
    let mut out = vec![0; end - start];
    for (addr, data) in chunks {
        out[addr - start..addr - start + data.len()].copy_from_slice(&data);
    }
    Ok(out)
}

fn symbols_rs(elf: &Path, names: &[&str]) -> Result<String> {
    let data = fs::read(elf)?;
    let file = object::File::parse(&*data)?;
    let mut out = String::new();
    for symbol in file.symbols() {
        let Ok(name) = symbol.name() else { continue };
        if names.contains(&name) {
            let upper = name.trim_start_matches("__").to_uppercase();
            out.push_str(&format!(
                "const {upper}:usize=0x{:08x};\n",
                symbol.address()
            ));
        }
    }
    Ok(out)
}

fn trace_has(trace: &str, pc: &str) -> bool {
    let needle = format!("0x000{}:", pc.to_lowercase());
    trace.lines().any(|l| l.to_lowercase().starts_with(&needle))
}

fn require_pcs(trace: &str, pcs: &[&str], what: &str) -> Result<()> {
    for pc in pcs {
        if !trace_has(trace, pc) {
            return Err(format!("{what}: PC {pc} not reached").into());
        }
    }
    Ok(())
}

fn forbid(trace: &str, invalid: bool, pcs: &[&str], what: &str) -> Result<()> {
    for line in trace.lines() {
        let lower = line.to_lowercase();
        if invalid
            && (lower.contains("invalid read")
                || lower.contains("invalid write")
                || lower.contains("bad offset")
                || lower.contains("unimplemented"))
        {
            return Err(format!("{what}: {line}").into());
        }
        if pcs
            .iter()
            .any(|pc| lower.starts_with(&format!("0x000{pc}:")))
        {
            return Err(format!("{what}: {line}").into());
        }
    }
    Ok(())
}

struct Trial {
    root: PathBuf,
    out: PathBuf,
    o: Options,
}

impl Trial {
    fn p(&self, name: &str) -> PathBuf {
        self.out.join(name)
    }

    fn guest_build(
        &self,
        bin: &str,
        features: &[&str],
        symbols: Option<&Path>,
        copy: &str,
    ) -> Result<PathBuf> {
        let mut env: Vec<(&str, &OsStr)> = vec![("TRIAL_DIR", self.out.as_os_str())];
        if let Some(s) = symbols {
            env.push(("TRIAL_SYMBOLS", s.as_os_str()));
        }
        let features = features.join(",");
        let mut args = vec![
            "build",
            "--profile",
            "guest",
            "--target",
            TARGET,
            "-p",
            "trial-guest",
            "--bin",
            bin,
        ];
        if !features.is_empty() {
            args.extend(["--features", &features]);
        }
        cargo(&self.root, &args, &env)?;
        let dest = self.p(copy);
        fs::copy(
            self.root
                .join("target")
                .join(TARGET)
                .join("guest")
                .join(bin),
            &dest,
        )?;
        Ok(dest)
    }

    fn run_startup(
        &self,
        scenario: u32,
        clocks: u32,
        guest: &str,
        image: &str,
    ) -> Result<(String, String)> {
        let trace = self.p(&format!("{guest}.trace"));
        let kernel = self.p(&format!("{guest}.elf"));
        let log = Guest {
            machine: "mps2-an386",
            kernel: &kernel,
            loads: vec![
                Load::Owned(self.p("vectors.bin"), 8),
                Load::Owned(self.p("n2.bin"), 0x77000),
                Load::Owned(self.p("rf.bin"), 0x27000),
                Load::Owned(self.p(&format!("{image}.bin")), 0x2e000),
                Load::Word(0x2004_0000, scenario),
                Load::Word(0x2004_0004, clocks),
            ],
            extra: vec![
                "-d".into(),
                "in_asm,guest_errors,unimp".into(),
                "-D".into(),
                trace.display().to_string(),
            ],
            timeout: Duration::from_secs(10),
            semihosting: true,
        }
        .run();
        let trace_text = fs::read_to_string(&trace).unwrap_or_default();
        Ok((log?, trace_text))
    }

    /// The flags the shell scripts exported to every step. The capture test reads them.
    fn flag_env<'a>(&'a self, dir: &'a OsString) -> Vec<(&'static str, &'a OsStr)> {
        let bit = |b: bool| OsStr::new(if b { "1" } else { "0" });
        let mut env = vec![
            ("TRIAL_DIR", dir.as_os_str()),
            ("FIRST_SAVE", bit(self.o.first_save)),
            ("SETTINGS_DIAGNOSTICS", bit(self.o.settings_diagnostics)),
            ("N2_REBOOT", bit(self.o.n2_reboot)),
            ("SPI_DIAGNOSTICS", bit(self.o.spi())),
        ];
        if let Some(review) = &self.o.review {
            env.push(("REVIEW_SHA256", OsStr::new(review.as_str())));
        }
        env
    }

    fn historical(&self) -> Result<()> {
        let root = &self.root;
        let history = pinned(&root.join(HISTORY), HISTORY_SHA256)?;
        pinned(&root.join(SDK), SDK_SHA256)?;
        cargo(
            root,
            &[
                "run",
                "--quiet",
                "-p",
                "neuron-inspect",
                "--",
                "--bootloader",
                HISTORY,
            ],
            &[],
        )?;
        if root.join(STANDALONE).is_file() {
            pinned(&root.join(STANDALONE), STANDALONE_SHA256)?;
            cargo(
                root,
                &[
                    "run",
                    "--quiet",
                    "-p",
                    "neuron-inspect",
                    "--",
                    "--bootloader",
                    STANDALONE,
                ],
                &[],
            )?;
        }
        let text = String::from_utf8(history)?;
        let cut = text
            .find("\n:020000041000")
            .map(|i| i + 1)
            .unwrap_or(text.len());
        let reference = ihex_bytes(&format!("{}:00000001FF\n", &text[..cut]))?;
        let sdk = hex(root, SDK, SDK_SHA256)?;
        if sdk[..0x26634] != reference[..0x26634] {
            return Err("S140 differs from the historical package".into());
        }
        fs::write(self.p("vectors.bin"), &sdk[8..])?;
        let n2 = &reference[0x77000..];
        if sha256(n2) != N2_SHA256 {
            return Err("historical N2 digest mismatch".into());
        }
        fs::write(self.p("n2.bin"), n2)?;
        Ok(())
    }

    fn startup_pcs(&self, scenario: u32) -> Vec<&'static str> {
        let mut pcs = vec![
            "00a80", "7ca8c", "7b5c0", "7b5c8", "7b5d4", "7b5fe", "7b698", "78958", "7bba4",
            "7c1dc", "7c1ea", "775c2", "002d4", "25fe0", "25fd8", "287f4", "28598", "2e100",
        ];
        pcs.push(if (scenario - 4).is_multiple_of(3) {
            "7bac8"
        } else {
            "78960"
        });
        if scenario >= 7 {
            pcs.extend(["794fc", "78f60"]);
        }
        if scenario >= 10 {
            pcs.extend(["7c1ce", "79e1e"]);
        }
        pcs
    }

    fn bounded_cases(&self, rc: bool) -> Result<()> {
        let (range, guest, last) = if rc {
            (25..=56, "rc", 56)
        } else {
            (1..=24, "bounded", 3)
        };
        let mut count = 0;
        for scenario in 4..=12u32 {
            for clocks in range.clone() {
                let expected = if clocks == last {
                    "stall N2 LFCLKSTAT"
                } else if !(scenario - 4).is_multiple_of(3) {
                    "blocked watchdog"
                } else if rc {
                    match clocks {
                        25 | 26 | 27 | 33 | 35 | 55 => "reached USB power check",
                        28 | 36..=50 => "blocked LF source",
                        29..=31 => "timeout LF",
                        32 | 34 | 52 => "lost clock",
                        51 => "timeout HF",
                        53 => "timeout RTC clear",
                        54 => "timeout RTC progress",
                        _ => return Err("unexpected RC case".into()),
                    }
                } else {
                    match clocks {
                        1 | 2 | 4 | 5 | 7..=11 | 13 | 18 | 19 => "reached USB power check",
                        6 | 23 => "timeout RTC clear",
                        12 | 22 => "timeout LF",
                        14 | 20 => "timeout HF",
                        15 => "blocked LF source",
                        16 | 21 => "lost clock",
                        17 | 24 => "timeout RTC progress",
                        _ => return Err("unexpected bounded case".into()),
                    }
                };
                let (log, trace) = self.run_startup(scenario, clocks, guest, "bounded")?;
                if !log.lines().any(|l| l == expected) {
                    eprint!("{log}");
                    return Err(format!("{guest} replay failed for boot {scenario} input {clocks}, expected {expected}").into());
                }
                forbid(&trace, true, &FORBIDDEN_STARTUP, guest)?;
                if clocks != last {
                    let pcs: &[&str] = if rc {
                        &[
                            "7b698", "7c482", "7c49a", "25fe0", "2600a", "287f4", "2e100",
                        ]
                    } else {
                        &["25fe0", "287f4", "2e100"]
                    };
                    require_pcs(&trace, pcs, guest)?;
                }
                count += 1;
            }
        }
        if rc {
            println!(
                "288 RC startup cases passed. 18 reached USB setup, 75 stopped on injected conflicts or faults, 186 refused inherited watchdogs and 9 stalled in N2."
            );
        } else {
            println!(
                "216 bounded clock cases matched. 36 reached USB setup, 33 stopped on clock or RTC faults, 138 refused inherited watchdogs and 9 stalled inside N2."
            );
        }
        let _ = count;
        Ok(())
    }

    fn loader(&self) -> Result<()> {
        let root = &self.root;
        self.historical()?;
        fs::write(self.p("prior.bin"), [])?;
        let mut profile_pages: Option<PathBuf> = None;
        let mut pins: Option<PathBuf> = None;
        if self.o.settings_diagnostics {
            let mut prior = TRIAL_RC;
            if self.o.first_save {
                prior = TRIAL_SETTINGS;
                let dir = PathBuf::from(format!("/dev/shm/defy-trial.{}", std::process::id()));
                fs::create_dir_all(&dir)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
                }
                pins = Some(dir.clone());
                let backup = std::env::var_os("DYGMA_BACKUP")
                    .ok_or("Set DYGMA_BACKUP to the local Bazecor export")?;
                let pin = dir.join("profile.pin");
                let status =
                    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
                        .current_dir(root)
                        .args([
                            "run",
                            "--offline",
                            "--locked",
                            "-p",
                            "neuron-inspect",
                            "--features",
                            "recovery",
                            "--example",
                            "settings-pin",
                            "--",
                            "--qemu",
                        ])
                        .arg(&backup)
                        .arg(&pin)
                        .status()?;
                if !status.success() {
                    return Err("settings pin generation failed".into());
                }
                let expected =
                    std::env::var_os("DEFY_SETTINGS_PIN").ok_or("DEFY_SETTINGS_PIN is required")?;
                if fs::read(&pin)? != fs::read(expected)? {
                    return Err("regenerated profile pin differs from DEFY_SETTINGS_PIN".into());
                }
                let fixture = fs::read(dir.join("profile.fixture"))?;
                let pages = dir.join("pages.bin");
                fs::write(&pages, fixture.get(..8192).ok_or("short profile fixture")?)?;
                profile_pages = Some(pages);
            }
            let elf = root.join(format!(
                "target/trial-candidate/{prior}/neuron-wireless.elf"
            ));
            let bytes = flash_image(&fs::read(&elf)?)?;
            if sha256(&bytes) != prior {
                return Err("archived prior image digest mismatch".into());
            }
            fs::write(self.p("prior.bin"), bytes)?;
        }
        let result = self.loader_inner(profile_pages.as_deref());
        if let Some(dir) = pins {
            let _ = fs::remove_dir_all(dir);
        }
        result
    }

    fn loader_inner(&self, profile: Option<&Path>) -> Result<()> {
        let root = &self.root;
        let dir: OsString = self.out.clone().into_os_string();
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
                "bootloader::tests::capture_historical_request",
            ],
            &[("TRIAL_DIR", &dir)],
        )?;
        if fs::metadata(self.p("request.bin"))?.len() != 4096 {
            return Err("request page capture is not 4096 bytes".into());
        }
        cargo(
            root,
            &[
                "test",
                "-p",
                "neuron-inspect",
                "--features",
                "flash",
                "--bin",
                "neuron-flash",
                "--",
                "--ignored",
                "--exact",
                "flash_tests::capture_application_streams",
            ],
            &self.flag_env(&dir),
        )?;
        let settings = self.guest_build("settings", &[], None, "settings.elf")?;
        let settings_env = settings.into_os_string();
        let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(root)
            .env("SETTINGS_ELF", &settings_env)
            .args([
                "test",
                "--locked",
                "--offline",
                "-p",
                "neuron-inspect",
                "--features",
                "flash",
                "--bin",
                "neuron-flash",
                "--",
                "--ignored",
                "--exact",
                "settings::tests::qemu::verified_restore",
            ])
            .output()?;
        let settings_log = String::from_utf8_lossy(&status.stdout).into_owned();
        print!("{settings_log}");
        if !settings_log
            .lines()
            .any(|l| l.starts_with("test result: ok. 1 passed;"))
        {
            return Err("settings restore replay failed".into());
        }
        let symbols = self.p("symbols.rs");
        self.guest_build("startup", &["historical"], Some(&symbols), "loader.elf")?;
        if fs::metadata(self.p("stock.bin"))?.len() != (0x52758 - 0x27000) as u64 {
            return Err("unexpected stock image length".into());
        }
        let loader = self.p("loader.elf");
        let identity_trace = self.p("identity.trace");
        eprint!(
            "{}",
            Guest {
                machine: "mps2-an386",
                kernel: &loader,
                loads: vec![
                    Load::Owned(self.p("stock.bin"), 0x27000),
                    Load::Owned(self.p("n2.bin"), 0x77000),
                    Load::Word(0x2004_0000, 1),
                ],
                extra: vec![
                    "-d".into(),
                    "in_asm".into(),
                    "-D".into(),
                    identity_trace.display().to_string(),
                ],
                timeout: Duration::from_secs(10),
                semihosting: true,
            }
            .run()?
        );
        let trace = fs::read_to_string(&identity_trace)?;
        require_pcs(
            &trace,
            &["79b02", "7c094", "79dee", "79e0c", "79eb4", "79ed4"],
            "identity",
        )?;
        forbid(
            &trace,
            false,
            &[
                "78640", "78650", "78680", "79c22", "79c3c", "79c4a", "79c64", "79c7a", "79e1e",
                "7c074", "7c0b6",
            ],
            "Unexpected flash or start path during loader identification",
        )?;
        println!(
            "Guarded install and rollback CRC prefixes passed with the expected source, damaged application, damaged RF and mismatched loader controls."
        );
        if fs::metadata(self.p("reinstall.guard"))?.len() > 0 {
            println!(
                "Reinstall and verified start prefix passed with the persistence build installed, occupied settings pages, damaged application and damaged RF."
            );
        }
        println!(
            "Five Rust CRC identification streams passed with matching snapshots and no observed NVMC calls. These simulations do not identify the installed device."
        );
        let entry_trace = self.p("entry.trace");
        eprint!(
            "{}",
            Guest {
                machine: "mps2-an386",
                kernel: &loader,
                loads: vec![
                    Load::Owned(self.p("vectors.bin"), 8),
                    Load::Owned(self.p("n2.bin"), 0x77000),
                    Load::Owned(self.p("stock.bin"), 0x27000),
                    Load::Owned(self.p("request.bin"), 0x30_0000),
                    Load::Word(0x2004_0000, 2),
                ],
                extra: vec![
                    "-d".into(),
                    "in_asm,guest_errors".into(),
                    "-D".into(),
                    entry_trace.display().to_string(),
                ],
                timeout: Duration::from_secs(30),
                semihosting: true,
            }
            .run()?
        );
        let trace = fs::read_to_string(&entry_trace)?;
        require_pcs(
            &trace,
            &[
                "41754", "486d4", "414b8", "414f4", "4151e", "41614", "416f0", "41710", "41846",
                "3f446", "3f6ae", "4350c", "43554", "43586", "41742", "00a80", "00416", "004cc",
                "005b4", "004f0", "004bc", "00a84", "7ca8c", "7b584", "7b6d6", "7ba90", "7b726",
                "7b758", "78662", "786ae", "7c1f2", "00aa4", "002d4", "7c226", "25fe0", "02fca",
                "25fd8", "287f4",
            ],
            "entry",
        )?;
        for line in trace.lines() {
            let l = line.to_lowercase();
            if l.contains("invalid read")
                || l.contains("invalid write")
                || ["005d8", "79c00", "7c094"]
                    .iter()
                    .any(|pc| l.starts_with(&format!("0x000{pc}:")))
            {
                return Err(
                    "Unexpected access or programming command during historical boot".into(),
                );
            }
        }
        println!(
            "Captured stock and Rust entry streams passed. Stock Focus gating, two page EEPROM erase requests and button free N2 entry matched. Rust record entry preserved both configuration pages."
        );
        println!(
            "12 MBR parameter cases, 198 N2 entry pairs and both S140 exits matched flash expectations."
        );
        for scenario in [13, 14, 4, 5, 6, 7, 8, 9, 10, 11, 12] {
            let (log, trace) = self.run_startup(scenario, 0, "loader", "application")?;
            eprint!("{log}");
            if scenario >= 13 {
                continue;
            }
            require_pcs(&trace, &self.startup_pcs(scenario), "watchdog")?;
            forbid(
                &trace,
                true,
                &FORBIDDEN_STARTUP,
                "Unexpected peripheral access, flash routine or timeout handler in watchdog case",
            )?;
        }
        println!(
            "Both MPU controls and nine MBR to Rust watchdog paths passed. N2 wrote RR0 without starting WDT. No reload observed from S140 through Rust main entry."
        );
        if !self.o.candidate {
            for scenario in 4..=12 {
                for clocks in 1..=9 {
                    let expected = match clocks {
                        1 | 2 | 8 | 9 => "reached USB power check",
                        3 => "stall N2 LFCLKSTAT",
                        4 | 7 => "stall Embassy HFCLKSTARTED",
                        5 => "stall Embassy LFCLKSTARTED",
                        _ => "stall Embassy RTC1",
                    };
                    let (log, trace) =
                        self.run_startup(scenario, clocks, "loader", "application")?;
                    if !log.lines().any(|l| l == expected) {
                        eprint!("{log}");
                        return Err(format!(
                            "Clock replay failed for boot {scenario} input {clocks}"
                        )
                        .into());
                    }
                    require_pcs(&trace, &["7b978"], "clock")?;
                    if clocks != 3 {
                        require_pcs(&trace, &["25fe0", "287f4", "2e100"], "clock")?;
                    }
                    forbid(
                        &trace,
                        true,
                        &FORBIDDEN_STARTUP,
                        "Unexpected access during clock replay",
                    )?;
                }
            }
            println!(
                "81 clock replays matched. 36 reached USB power setup and 45 remained in the expected wait for 4096 reads."
            );
        }
        if self.o.bounded_clocks {
            if self.o.candidate {
                if fs::read(self.p("application.bin"))? != fs::read(self.p("bounded.bin"))? {
                    return Err("candidate differs from the bounded build".into());
                }
            } else {
                self.bounded_build(false)?;
            }
            if self.o.rc_trial {
                let symbols = self.p("bounded.rs");
                self.guest_build(
                    "startup",
                    &["historical", "bounded", "rc-replay"],
                    Some(&symbols),
                    "rc.elf",
                )?;
                self.bounded_cases(true)?;
            } else {
                let symbols = self.p("bounded.rs");
                self.guest_build(
                    "startup",
                    &["historical", "bounded"],
                    Some(&symbols),
                    "bounded.elf",
                )?;
                self.bounded_cases(false)?;
            }
        }
        let loader_trace = self.p("loader.trace");
        let mut loads = Vec::new();
        if let Some(pages) = profile {
            loads.push(Load::Owned(pages.to_path_buf(), 0x3e_0000));
        }
        loads.extend([
            Load::Owned(self.p("vectors.bin"), 8),
            Load::Owned(self.p("n2.bin"), 0x77000),
            Load::Owned(self.p("rf.bin"), 0x27000),
            Load::Owned(self.p("stock.bin"), 0x18_0000),
            Load::Owned(self.p("application.bin"), 0x2e000),
        ]);
        eprint!(
            "{}",
            Guest {
                machine: "mps2-an386",
                kernel: &loader,
                loads,
                extra: vec![
                    "-d".into(),
                    "in_asm".into(),
                    "-D".into(),
                    loader_trace.display().to_string(),
                ],
                timeout: Duration::from_secs(180),
                semihosting: true,
            }
            .run()?
        );
        let trace = fs::read_to_string(&loader_trace)?;
        require_pcs(
            &trace,
            &[
                "7bbce", "7c1ae", "7c1ce", "7c1dc", "7ae2c", "7ae60", "77ab0", "780d0", "79f7c",
                "7bbba", "7bf10", "79a94", "7c06a", "7c064", "78780", "79eb4", "79ed4", "7c0b6",
                "79c64", "79c7a", "79e1e", "7bba8", "78b5c", "7ab70", "7996c", "78f80", "79006",
                "7a508", "7c1ea", "7a6bc", "7a640", "795ec", "796b2", "7a658", "7a696", "78c4c",
                "79b02", "7c094", "79dee", "79e0c", "79c00", "78c38", "788bc", "78650", "7885c",
                "78680", "7c1f2", "775c2", "00aa4", "002d4", "7c236", "7c23a", "7c246", "25fe0",
                "25fd8", "287f4", "28598", "2e100",
            ],
            "loader",
        )?;
        println!(
            "N2 matched all 93 USB bytes with both erase limits. Unsized erase requested 80 historical pages and 78 with the simulated lower limit."
        );
        let pages = fs::metadata(self.p("application.bin"))?
            .len()
            .div_ceil(4096);
        if self.o.first_save {
            println!(
                "Per limit, 879 upgrade states with blank settings and 1204 rollback states each with blank and saved settings. Replayed stock over all 3287 states and checked flash from address 4."
            );
        } else {
            println!(
                "Application only install and stock rollback passed at both limits, including CRC and {} install and 74 rollback interruptions per limit.",
                2 * pages
            );
        }
        println!(
            "Historical parser accepted both application streams at each limit. All 72 split erase requests waited for completion. Empty lengths selected unsized erase."
        );
        println!(
            "Historical CRC32 parser accepted both application and combined checks at both limits. All 108 split requests and 40 payload boundary checks passed."
        );
        println!(
            "Historical button selection passed 27 cases. Erase and write requests matched the page model including the trailing word."
        );
        println!(
            "517 start cases reached handoff. 256 full replies, 4 partial replies, 129 stalled transfers and 128 with DTR cleared."
        );
        println!(
            "Historical handoff reached Rust with both masks clear in 320 SVC and 320 fallback cases."
        );
        self.guest_build("routes", &["historical"], None, "routes.elf")?;
        let routes = self.p("routes.elf");
        let log = Guest {
            machine: "mps2-an511",
            kernel: &routes,
            loads: vec![
                Load::Owned(self.p("vectors.bin"), 8),
                Load::Owned(self.p("rf.bin"), 0x27000),
            ],
            extra: Vec::new(),
            timeout: Duration::from_secs(20),
            semihosting: true,
        }
        .run()?;
        print!("{log}");
        check(
            &log,
            &[
                Expect::Prefix("interrupts matched 4096"),
                Expect::Prefix("interrupts matched 7296"),
            ],
        )
    }

    /// The patched Embassy build, formerly `tools/trial/bounded/build.sh`.
    fn bounded_build(&self, rc: bool) -> Result<()> {
        let root = &self.root;
        let work = self.p("clock-build");
        if work.exists() {
            fs::remove_dir_all(&work)?;
        }
        fs::create_dir_all(&work)?;
        let hal_src = registry_crate("embassy-nrf-0.11.0")?;
        pinned(&hal_src.join("src/lib.rs"), HAL_LIB_SHA256)?;
        pinned(&hal_src.join("src/time_driver.rs"), HAL_TIME_SHA256)?;
        let hal = work.join("hal");
        copy_tree(&hal_src, &hal)?;
        let patches = root.join("tools/xtask/patches/embassy-nrf-clock");
        let clock = hal.join("src/trial_clock.rs");
        fs::copy(patches.join("trial_clock.rs"), &clock)?;
        if rc || self.o.rc_trial {
            fs::copy(patches.join("selector.rs"), hal.join("src/selector.rs"))?;
            edit(&clock, |t| {
                let mut out = String::new();
                let mut skipping = false;
                let mut replaced = false;
                for line in t.split_inclusive('\n') {
                    if !replaced && line.trim_end_matches('\n') == "    if !lf_ready() {" {
                        skipping = true;
                        continue;
                    }
                    if skipping {
                        if line.trim_end_matches('\n') == "    }" {
                            skipping = false;
                            replaced = true;
                            out.push_str("    select_rc();\n");
                        }
                        continue;
                    }
                    out.push_str(line);
                }
                if !replaced {
                    return Err("lf_ready block not found".into());
                }
                let out = sed_lines(
                    &out,
                    "    if !hf_ready() || !lf_ready() {",
                    "!lf_ready()",
                    "!lf_ready() || !selector::rc_ready(CLOCK) || RTC1.prescaler().read().0 != 0",
                )?;
                Ok(out + &fs::read_to_string(patches.join("rc_prepare.rs"))?)
            })?;
        }
        edit(&hal.join("src/lib.rs"), |t| {
            let lines: Vec<&str> = t.split_inclusive('\n').collect();
            let mut out = String::new();
            for (i, line) in lines.iter().enumerate() {
                let number = i + 1;
                if number == 795 {
                    out.push_str("pub mod trial_clock;\n");
                }
                if (1158..=1258).contains(&number) {
                    if number == 1158 {
                        out.push_str("    trial_clock::verify();\n");
                    }
                    continue;
                }
                out.push_str(line);
            }
            Ok(out)
        })?;
        edit(&hal.join("src/time_driver.rs"), |t| {
            let mut out = String::new();
            for (i, line) in t.split_inclusive('\n').enumerate() {
                if i + 1 == 211 {
                    out.push_str("            crate::trial_clock::wait(crate::trial_clock::Fault::RtcClear, || r.counter().read().0 == 0);\n");
                    out.push_str("            crate::trial_clock::wait(crate::trial_clock::Fault::RtcProgress, || r.counter().read().0 != 0);\n");
                    out.push_str("            crate::trial_clock::verify();\n");
                } else {
                    out.push_str(line);
                }
            }
            Ok(out)
        })?;
        for item in ["Cargo.toml", "Cargo.lock"] {
            fs::copy(root.join(item), work.join(item))?;
        }
        for dir in [
            "keyboards",
            "crates",
            "fixtures",
            "qemu",
            "tools/neuron-inspect",
            "tools/xtask",
            "tools/qemu-trace",
        ] {
            copy_tree(&root.join(dir), &work.join(dir))?;
        }
        let mut manifest = fs::OpenOptions::new()
            .append(true)
            .open(work.join("Cargo.toml"))?;
        manifest.write_all(b"\n[patch.crates-io]\nembassy-nrf = { path = \"hal\" }\n")?;
        edit(
            &work.join("keyboards/dygma/defy/neuron-wireless/src/main.rs"),
            |t| {
                let mut out = String::new();
                let mut done = 0;
                for line in t.split_inclusive('\n') {
                    if line.contains("let p = embassy_nrf::init(config);") {
                        out.push_str("    embassy_nrf::trial_clock::prepare();\n");
                        done += 1;
                    }
                    out.push_str(line);
                }
                if done == 0 {
                    return Err("init anchor not found".into());
                }
                Ok(out)
            },
        )?;
        edit(&work.join("Cargo.lock"), |t| {
            let mut out = String::new();
            let mut inside = false;
            for line in t.split_inclusive('\n') {
                if line.trim_end() == "name = \"embassy-nrf\"" {
                    inside = true;
                }
                if inside && (line.starts_with("source =") || line.starts_with("checksum =")) {
                    continue;
                }
                if inside && line.starts_with("dependencies =") {
                    inside = false;
                }
                out.push_str(line);
            }
            Ok(out)
        })?;
        let mut features = String::from("dygma-neuron-wireless/device");
        if self.o.spi() || rc {
            features.push_str(",dygma-neuron-wireless/spi-diagnostics");
        }
        if self.o.settings_diagnostics {
            features.push_str(",dygma-neuron-wireless/settings-diagnostics");
        }
        if self.o.first_save {
            std::env::var_os("DEFY_SETTINGS_PIN")
                .ok_or("First save requires an independent profile pin")?;
            features.push_str(",dygma-neuron-wireless/first-save");
        }
        if self.o.n2_reboot || rc {
            features.push_str(",dygma-neuron-wireless/n2-reboot");
        }
        let manifest_path = work.join("Cargo.toml").display().to_string();
        let target_dir = work.join("target").display().to_string();
        cargo(
            root,
            &[
                "build",
                "--manifest-path",
                &manifest_path,
                "--target-dir",
                &target_dir,
                "--release",
                "--target",
                TARGET,
                "-p",
                "dygma-neuron-wireless",
                "--features",
                &features,
                "-p",
                "focus-protocol",
            ],
            &[],
        )?;
        let elf = work
            .join("target")
            .join(TARGET)
            .join("release/dygma-neuron-wireless");
        fs::copy(&elf, self.p("candidate.elf"))?;
        fs::write(self.p("bounded.bin"), flash_image(&fs::read(&elf)?)?)?;
        fs::write(
            self.p("bounded.rs"),
            symbols_rs(
                &elf,
                &[
                    "main",
                    "neuron_clock_fault",
                    "__sdata",
                    "__edata",
                    "__sidata",
                    "__sbss",
                    "__ebss",
                ],
            )?,
        )?;
        Ok(())
    }
}

fn fresh(root: &Path, name: &str) -> Result<PathBuf> {
    let out = root.join("target/scratch").join(name);
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    fs::create_dir_all(&out)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&out, fs::Permissions::from_mode(0o700))?;
    }
    Ok(out)
}

pub fn run(root: &Path, o: Options) -> Result<()> {
    if o.rc_trial && (!o.candidate || !o.n2_reboot || !o.spi()) {
        return Err("--rc-trial requires --candidate --n2-reboot --spi-diagnostics".into());
    }
    let backup =
        std::env::var_os("DYGMA_BACKUP").ok_or("Set DYGMA_BACKUP to the local Bazecor export")?;
    if o.first_save && (o.review.is_none() || !o.rc_trial || !o.settings_diagnostics) {
        return Err(
            "--first-save requires --review-sha256, --rc-trial and --settings-diagnostics".into(),
        );
    }
    if o.n2_reboot && !o.candidate {
        return Err("--n2-reboot requires --candidate".into());
    }
    if o.candidate && !o.historical {
        return Err("--candidate requires --historical".into());
    }
    let mut o = o;
    if o.candidate {
        o.bounded_clocks = true;
    }
    let trial = Trial {
        root: root.to_path_buf(),
        out: fresh(root, "trial")?,
        o,
    };
    let elf = if trial.o.candidate {
        trial.bounded_build(false)?;
        trial.p("candidate.elf")
    } else {
        cargo(
            root,
            &[
                "build",
                "--release",
                "--target",
                TARGET,
                "-p",
                "dygma-neuron-wireless",
                "--features",
                "dygma-neuron-wireless/device",
                "-p",
                "focus-protocol",
            ],
            &[],
        )?;
        root.join("target")
            .join(TARGET)
            .join("release/dygma-neuron-wireless")
    };
    let inspection = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .args([
            "run",
            "--locked",
            "--offline",
            "--quiet",
            "-p",
            "neuron-inspect",
            "--",
            "--verify",
            RELEASE,
            RADIO,
        ])
        .arg(&elf)
        .output()?;
    let text = String::from_utf8_lossy(&inspection.stdout).into_owned();
    print!("{text}");
    if !inspection.status.success() {
        eprint!("{}", String::from_utf8_lossy(&inspection.stderr));
        return Err("inspection failed".into());
    }
    fs::write(trial.p("inspection"), &text)?;
    let image = stock(root)?;
    fs::write(trial.p("stock.bin"), &image)?;
    fs::write(trial.p("rf.bin"), &image[..0x2e000 - 0x27000])?;
    let application = flash_image(&fs::read(&elf)?)?;
    fs::write(trial.p("application.bin"), &application)?;
    let digest = text
        .lines()
        .find_map(|l| l.strip_prefix("Application SHA256 "))
        .ok_or("inspection lacks the application digest")?
        .to_string();
    if let Some(review) = &trial.o.review
        && trial.o.first_save
        && *review != digest
    {
        return Err("Persistence build differs from review image".into());
    }
    if sha256(&application) != digest {
        return Err("flattened application differs from the inspected digest".into());
    }
    let combined = text
        .lines()
        .find_map(|l| {
            l.strip_prefix("Simulated combined bytes ")
                .and_then(|r| r.rsplit(' ').next())
        })
        .ok_or("inspection lacks the combined digest")?;
    let mut joined = image[..0x7000].to_vec();
    joined.extend_from_slice(&application);
    if sha256(&joined) != combined {
        return Err("combined digest mismatch".into());
    }
    fs::write(
        trial.p("symbols.rs"),
        symbols_rs(
            &elf,
            &["main", "__sdata", "__edata", "__sidata", "__sbss", "__ebss"],
        )?,
    )?;
    let startup = trial.guest_build("startup", &[], Some(&trial.p("symbols.rs")), "startup.elf")?;
    let trace_path = trial.p("trace");
    eprint!(
        "{}",
        Guest {
            machine: "mps2-an386",
            kernel: &startup,
            loads: vec![
                Load::Owned(trial.p("rf.bin"), 0x27000),
                Load::Owned(trial.p("application.bin"), 0x2e000),
            ],
            extra: vec![
                "-d".into(),
                "in_asm".into(),
                "-dfilter".into(),
                "0x27000..0x2dfff".into(),
                "-D".into(),
                trace_path.display().to_string(),
            ],
            timeout: Duration::from_secs(10),
            semihosting: true,
        }
        .run()?
    );
    let trace = fs::read_to_string(&trace_path)?;
    require_pcs(
        &trace,
        &[
            "287f4", "28468", "2852e", "2856e", "27258", "2733c", "27234", "28590", "28598",
        ],
        "RF startup",
    )?;
    for line in trace.lines() {
        let lower = line.to_lowercase();
        if [
            " msr", "\tmsr", " cpsid", "\tcpsid", " cpsie", "\tcpsie", " svc", "\tsvc",
        ]
        .iter()
        .any(|w| lower.contains(w))
        {
            return Err(format!("Unexpected special register write, mask change or supervisor call in RF startup: {line}").into());
        }
    }
    println!(
        "RF startup passed 32 direct, 320 full and 320 instrumented cases. PRIMASK and BASEPRI unchanged at four RF checkpoints and Rust main."
    );
    let elf_arg = elf.display().to_string();
    for args in [
        vec![RELEASE, RADIO],
        vec![RELEASE, RADIO, "--elf", &elf_arg],
        vec![RELEASE, RADIO, "--elf", &elf_arg, "--combined"],
    ] {
        let mut full = vec![
            "run",
            "--quiet",
            "-p",
            "neuron-inspect",
            "--features",
            "flash",
            "--bin",
            "neuron-flash",
            "--",
        ];
        full.extend(args);
        cargo(root, &full, &[])?;
    }
    if trial.o.historical {
        trial.loader()?;
    }
    let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .args([
            "run",
            "--locked",
            "--offline",
            "--quiet",
            "-p",
            "neuron-inspect",
            "--features",
            "recovery",
            "--bin",
            "neuron-recovery",
            "--",
            "--replay",
        ])
        .arg(&backup)
        .status()?;
    if !status.success() {
        return Err("private backup replay failed".into());
    }
    let tests = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .args([
            "test",
            "--locked",
            "--offline",
            "-p",
            "dygma-neuron-wireless",
            "--test",
            "usb",
            "--",
            "--ignored",
            "--exact",
            "sockets::trial::volatile_restore_and_wired_typing",
            "private_backup_over_emulated_cdc",
        ])
        .output()?;
    let out = String::from_utf8_lossy(&tests.stdout);
    print!("{out}");
    if !out
        .lines()
        .any(|l| l.starts_with("test result: ok. 2 passed;"))
    {
        return Err("private USB replays failed".into());
    }
    if trial.o.candidate {
        let dest = root.join("target/trial-candidate").join(&digest);
        fs::create_dir_all(&dest)?;
        let mut manifest = String::from(
            "Offline review only. Installed loader, erase scope and recovery remain unverified.\n",
        );
        let flag = |b: bool| if b { 1 } else { 0 };
        manifest.push_str(&format!(
            "Guarded software reboot feature (1 enabled, 0 disabled) {}\n",
            flag(trial.o.n2_reboot)
        ));
        manifest.push_str(&format!(
            "Internal RC trial (1 enabled, 0 disabled) {}\n",
            flag(trial.o.rc_trial)
        ));
        manifest.push_str(&format!(
            "SPI diagnostics feature (1 enabled, 0 disabled) {}\n",
            flag(trial.o.spi())
        ));
        manifest.push_str(&format!(
            "Settings diagnostics feature (1 enabled, 0 disabled) {}\n",
            flag(trial.o.settings_diagnostics)
        ));
        manifest.push_str(&format!(
            "First save and key confirmation (1 enabled, 0 disabled) {}\n",
            flag(trial.o.first_save)
        ));
        manifest.push_str(&text);
        manifest.push_str(&format!(
            "Candidate ELF SHA256 {}\n",
            sha256(&fs::read(&elf)?)
        ));
        fs::copy(&elf, dest.join("neuron-wireless.elf"))?;
        fs::write(dest.join("manifest.txt"), manifest)?;
        println!(
            "Offline review candidate saved in {}",
            dest.strip_prefix(root)?.display()
        );
    }
    Ok(())
}

/// Writes the historical loader inputs (`vectors.bin`, `n2.bin`) into `out`.
pub fn historical_into(root: &Path, out: &Path) -> Result<()> {
    Trial {
        root: root.to_path_buf(),
        out: out.to_path_buf(),
        o: Options::default(),
    }
    .historical()
}

/// The internal RC selector replay, formerly `tools/trial/bounded/rc.sh`.
pub fn rc(root: &Path) -> Result<()> {
    let o = Options {
        n2_reboot: true,
        spi_diagnostics: Some(true),
        ..Options::default()
    };
    let trial = Trial {
        root: root.to_path_buf(),
        out: fresh(root, "rc-replay")?,
        o,
    };
    trial.historical()?;
    let image = stock(root)?;
    fs::write(trial.p("rf.bin"), &image[..0x2e000 - 0x27000])?;
    trial.bounded_build(true)?;
    let symbols = trial.p("bounded.rs");
    trial.guest_build(
        "startup",
        &["historical", "bounded", "rc-replay"],
        Some(&symbols),
        "rc.elf",
    )?;
    trial.bounded_cases(true)
}
