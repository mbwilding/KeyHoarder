//! The offline trial rehearsal, formerly `tools/trial/{run,loader,historical}.sh` and
//! `tools/trial/bounded/{build,run,rc,rc_cases}.sh`.

use crate::{
    Result,
    harness::{
        Expect, Guest, Load, RELEASE, TARGET, cargo, check, copy_tree, copy_workspace, edit,
        pinned, registry_crate, scratch, sed_lines, sha256, stock, thumb_dir,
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

mod scanner;
mod stack;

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
const CAPTURE_SOURCE: &str = "739392db64b524c3efb6a3435e7d59b664500fb80ddd9506e033f45beede16ca";
const RADIO_SIZE: &str = r#"profile.release.package.dygma-neuron-wireless.opt-level="z""#;
const DOCK_INSTALLED: &str = "4b590b52c426616a6a9af9377e5ca56faeadee14bcf9b4b9ddf3a307798b9251";
const DOCK_RETURN: &str = "89c0433eafd0395a125ad405137ce9c82ae547c17c1577ad1f0808bd70949484";
const SURVEY_RETURN: &str = "0498c0b2ad0281bb36361556b1f8e4a8ae320fe8626d7b7db09e4a9528e8ff78";
const PRIOR_RADIO: &str = "2693e27a65553f986b89df8c8bd631224c0652d34b26ddaa541f58a49e258e18";
const PRIOR_RECOVERY: &str = "7c94ae7146a694da63a71c6f6f9c1af75bce567e96d930e517de98c258d6ac7d";
const INSTALLED_HID: &str = "67f4e6afab5c4a339520596675653098c7ae0e08a3cdb33a66bfa3deeb251afb";
const TRIAL_SETTINGS: &str = "b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a";
const FORBIDDEN_STARTUP: [&str; 3] = ["78650", "78680", "7ca50"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HalfDiagnostic {
    Probe,
    Capture,
    Recovery,
    RecoveryUpdate,
    RadioTrial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RfBuild {
    Timed,
    Continuous,
    Combined,
    Runtime,
}

#[derive(Default, Clone)]
pub struct Options {
    pub release_run: Option<u64>,
    pub candidate: bool,
    stock_survey: bool,
    keyhoarder_survey: bool,
    rf: Option<RfBuild>,
    rf_check: bool,
    ble_config: bool,
    dock_check: bool,
    dock_recovery: bool,
    battery_trace: bool,
    paged_trial: Option<PathBuf>,
    pub historical: bool,
    pub bounded_clocks: bool,
    pub rc_trial: bool,
    pub n2_reboot: bool,
    pub spi_diagnostics: Option<bool>,
    pub settings_diagnostics: bool,
    pub first_save: bool,
    pub half: Option<HalfDiagnostic>,
    pub upgrade: bool,
    pub review: Option<String>,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Self> {
        if args == ["--dock-battery-check"] {
            return Ok(Self {
                battery_trace: true,
                ..Self::parse(&["--dock-recovery-check"])?
            });
        }
        let rf = match args {
            ["--rf-typing-trial"] => Some(RfBuild::Timed),
            ["--rf-only-trial"] => Some(RfBuild::Continuous),
            ["--rf-runtime-check" | "--rf-runtime-trial"] => Some(RfBuild::Runtime),
            [
                "--rf-controller-check"
                | "--rf-controller-trial"
                | "--dock-config-check"
                | "--dock-check"
                | "--ble-config-check"
                | "--dock-recovery-check",
            ] => Some(RfBuild::Combined),
            _ => None,
        };
        if rf.is_some() {
            return Ok(Self {
                rf,
                rf_check: matches!(
                    args,
                    ["--rf-runtime-check"
                        | "--rf-controller-check"
                        | "--dock-config-check"
                        | "--dock-check"
                        | "--ble-config-check"
                        | "--dock-recovery-check"]
                ),
                ble_config: matches!(
                    args,
                    ["--ble-config-check" | "--dock-config-check" | "--dock-recovery-check"]
                ),
                dock_check: matches!(
                    args,
                    ["--dock-check" | "--dock-recovery-check" | "--dock-config-check"]
                ),
                dock_recovery: args == ["--dock-recovery-check"],
                bounded_clocks: matches!(args, ["--dock-recovery-check" | "--ble-config-check"]),
                historical: true,
                candidate: true,
                rc_trial: true,
                n2_reboot: true,
                settings_diagnostics: true,
                first_save: true,
                upgrade: true,
                half: Some(HalfDiagnostic::RadioTrial),
                ..Self::default()
            });
        }
        if let ["--paged-trial", dir] = args {
            return Ok(Self {
                paged_trial: Some(PathBuf::from(dir)),
                historical: true,
                candidate: true,
                rc_trial: true,
                n2_reboot: true,
                ..Self::default()
            });
        }
        if args == ["--keyhoarder-survey"] {
            return Ok(Self {
                keyhoarder_survey: true,
                historical: true,
                candidate: true,
                rc_trial: true,
                n2_reboot: true,
                ..Self::default()
            });
        }
        if args == ["--pairing-survey"] {
            return Ok(Self {
                stock_survey: true,
                historical: true,
                candidate: true,
                rc_trial: true,
                ..Self::default()
            });
        }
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
                "--half-probe" | "--half-capture" | "--half-recovery" | "--recovery-update"
                | "--radio-trial" => {
                    if o.half.is_some() {
                        return Err("choose one half diagnostic".into());
                    }
                    o.half = Some(match *arg {
                        "--half-probe" => HalfDiagnostic::Probe,
                        "--half-capture" => HalfDiagnostic::Capture,
                        "--radio-trial" => HalfDiagnostic::RadioTrial,
                        "--recovery-update" => HalfDiagnostic::RecoveryUpdate,
                        _ => HalfDiagnostic::Recovery,
                    });
                }
                "--upgrade" => o.upgrade = true,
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

    fn uses_bluetooth_baseline(&self) -> bool {
        self.rf.is_some() || self.keyhoarder_survey || self.paged_trial.is_some()
    }

    fn confirmation_flags(&self) -> String {
        format!(
            "First save (1 enabled, 0 disabled) {}\nKey confirmation (1 enabled, 0 disabled) {}\n",
            u8::from(self.first_save),
            u8::from(self.first_save || self.uses_bluetooth_baseline())
        )
    }

    fn round_trip(&self) -> bool {
        self.uses_bluetooth_baseline()
            || matches!(
                self.half,
                Some(
                    HalfDiagnostic::Capture
                        | HalfDiagnostic::Recovery
                        | HalfDiagnostic::RecoveryUpdate
                        | HalfDiagnostic::RadioTrial
                )
            )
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
            thumb_dir(&self.root).join(TARGET).join("guest").join(bin),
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
            ("UPGRADE", bit(self.o.upgrade)),
            ("HALF_CAPTURE", bit(self.o.round_trip())),
            ("PAIRING_SURVEY", bit(self.o.stock_survey)),
            ("KEYHOARDER_SURVEY", bit(self.o.keyhoarder_survey)),
            (
                "BLE_CONFIG",
                bit(self.o.ble_config && !self.o.dock_recovery),
            ),
            ("DOCK_RECOVERY", bit(self.o.dock_recovery)),
            ("DOCK_BATTERY", bit(self.o.battery_trace)),
            ("RF_INTEGRATED", bit(self.o.rf == Some(RfBuild::Combined))),
            ("RF_RUNTIME", bit(self.o.rf == Some(RfBuild::Runtime))),
            ("RF_CONTROLLER", bit(self.o.rf == Some(RfBuild::Continuous))),
            ("RF_TYPING", bit(self.o.rf == Some(RfBuild::Timed))),
            ("PAGED_TRIAL", bit(self.o.paged_trial.is_some())),
            (
                "RADIO_TRIAL",
                bit(self.o.half == Some(HalfDiagnostic::RadioTrial)),
            ),
            (
                "RECOVERY_UPDATE",
                bit(self.o.half == Some(HalfDiagnostic::RecoveryUpdate)),
            ),
            (
                "HALF_RECOVERY",
                bit(self.o.half == Some(HalfDiagnostic::Recovery)),
            ),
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
        fs::write(self.p("s140.bin"), &sdk[0x1000..0x26634])?;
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

    fn build_neuron(&self, target: &Path, args: &[&str]) -> Result<()> {
        self.build_neuron_for(target, args, "dygma/defy")
    }

    fn build_neuron_for(&self, target: &Path, args: &[&str], keyboard: &str) -> Result<()> {
        let status = crate::firmware::controller_command(&self.root)
            .envs(
                self.o
                    .release_run
                    .map(|n| ("GITHUB_RUN_NUMBER", n.to_string())),
            )
            .env("KEYBOARD", keyboard)
            .args([
                "--offline",
                "--target",
                TARGET,
                "-p",
                "dygma-neuron-wireless",
                "--target-dir",
            ])
            .arg(target)
            .args(args)
            .status()?;
        if !status.success() {
            return Err("Neuron build failed".into());
        }
        Ok(())
    }

    fn radio_guest(&self) -> Result<()> {
        self.build_neuron(
            &thumb_dir(&self.root),
            &[
                "--features",
                if self.o.ble_config {
                    "radio-guest,first-save,ble-config"
                } else {
                    "radio-guest"
                },
                "--config",
                RADIO_SIZE,
                "--bin",
                "radio-guest",
            ],
        )?;
        let guest = thumb_dir(&self.root)
            .join(TARGET)
            .join("release/radio-guest");
        let vectors = self.p("radio-vectors.bin");
        fs::write(&vectors, crate::harness::section(&guest, ".vector_table")?)?;
        for case in 0..52 {
            Guest {
                machine: "mps2-an386",
                kernel: &guest,
                loads: vec![Load::File(&vectors, 0), Load::Word(0x2004_0000, case)],
                extra: vec![],
                timeout: Duration::from_secs(5),
                semihosting: true,
            }
            .run()
            .map_err(|e| format!("S140 scenario {case} failed. {e}"))?;
        }
        println!(
            "S140 SVC rehearsal passed 52 simulated cases including dock broadcasts, dock power and USB return, cancellation, pairing, saved host reconnects, rejected hosts, subscription restoration, cabled typing and deliberate USB return."
        );
        Ok(())
    }

    fn dock_gateway(&self) -> bool {
        self.o.paged_trial.is_some() && self.p("clock-build/scanner.dock").is_file()
    }

    fn loader(&self) -> Result<()> {
        let root = &self.root;
        self.historical()?;
        fs::write(self.p("prior.bin"), [])?;
        if self.o.settings_diagnostics || self.o.uses_bluetooth_baseline() {
            let prior = if self.o.battery_trace {
                DOCK_INSTALLED
            } else if self.o.dock_recovery {
                DOCK_RETURN
            } else if self.dock_gateway() {
                DOCK_INSTALLED
            } else if self.o.uses_bluetooth_baseline() {
                SURVEY_RETURN
            } else if self.o.half == Some(HalfDiagnostic::RadioTrial) {
                PRIOR_RADIO
            } else if self.o.half == Some(HalfDiagnostic::RecoveryUpdate) {
                PRIOR_RECOVERY
            } else if self.o.round_trip() {
                CAPTURE_SOURCE
            } else if self.o.upgrade {
                INSTALLED_HID
            } else if self.o.first_save {
                TRIAL_SETTINGS
            } else {
                TRIAL_RC
            };
            let elf = root.join(format!(
                "target/trial-candidate/{prior}/neuron-wireless.elf"
            ));
            let bytes = flash_image(&fs::read(&elf)?)?;
            if sha256(&bytes) != prior {
                return Err("archived prior image digest mismatch".into());
            }
            fs::write(self.p("prior.bin"), bytes)?;
        }
        self.loader_inner()
    }

    fn loader_inner(&self) -> Result<()> {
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
                "n2::tests::capture_historical_request",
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
        let symbols = self.p("symbols.rs");
        let features: &[&str] = if self.o.stock_survey {
            &["stock-survey"]
        } else {
            &["historical"]
        };
        self.guest_build("startup", features, Some(&symbols), "loader.elf")?;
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
                    Load::Owned(self.p("s140.bin"), 0x1000),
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
        if self.o.round_trip() {
            println!(
                "Capture return guard passed with occupied settings, damaged application and damaged RF controls."
            );
        } else if fs::metadata(self.p("reinstall.guard"))?.len() > 0 {
            println!(
                "Reinstall and verified start prefix passed with the persistence build installed, occupied settings pages, damaged application and damaged RF."
            );
        }
        println!(
            "Five N2 identification streams and S140 comparisons passed with matching snapshots and no observed NVMC calls. These simulations do not identify the installed device."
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
            "Captured stock entry streams passed. Stock Focus gating, two page EEPROM erase requests and button free N2 entry matched. Rust request page entry preserved both configuration pages."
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
        let loads = vec![
            Load::Owned(self.p("vectors.bin"), 8),
            Load::Owned(self.p("n2.bin"), 0x77000),
            Load::Owned(self.p("rf.bin"), 0x27000),
            Load::Owned(self.p("stock.bin"), 0x18_0000),
            Load::Owned(self.p("application.bin"), 0x2e000),
        ];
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
        if self.o.first_save || self.o.stock_survey || self.o.uses_bluetooth_baseline() {
            let len = fs::metadata(self.p("application.bin"))?.len() as usize;
            let cuts = |target: usize| {
                let erase = if self.dock_gateway() {
                    0x5a000 - 0x2e000
                } else if self.o.rf == Some(RfBuild::Combined) {
                    target.max(len)
                } else {
                    target
                };
                erase.div_ceil(4096) + target.div_ceil(128)
            };
            let (install, rollback) = (cuts(len), cuts(0x52758 - 0x2e000));
            if self.o.stock_survey {
                println!(
                    "Per limit, {install} survey installs and {rollback} stock returns each with blank and patterned storage. Stock recovery checked over all {} states from address 4. Offline only. Stock Focus entry may erase settings.",
                    2 * (install + rollback)
                );
            } else if self.o.round_trip() {
                let restore = cuts(fs::metadata(self.p("prior.bin"))?.len() as usize);
                println!(
                    "Per limit, {install} diagnostic installs, {restore} HID returns and {rollback} stock rollbacks each with blank and saved settings. Stock recovery checked over all {} states from address 4.",
                    2 * (install + restore + rollback)
                );
            } else {
                println!(
                    "Per limit, {install} install states with blank settings and {rollback} rollback states each with blank and saved settings. Replayed stock over all {} states and checked flash from address 4.",
                    install + 2 * rollback
                );
            }
        } else {
            println!(
                "Application only install and stock rollback passed at both limits, including CRC and {} install and 74 rollback interruptions per limit.",
                2 * pages
            );
        }
        println!(
            "Historical parser accepted the application streams at each limit. All 72 split erase requests waited for completion. Empty lengths selected unsized erase."
        );
        let replays = if self.o.round_trip() {
            6
        } else if self.o.stock_survey {
            4
        } else {
            2
        };
        println!(
            "Historical CRC32 parser accepted both application and combined checks at both limits. All {} split requests and {} payload boundary checks passed.",
            replays * 2 * 27,
            replays * 2 * 10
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
                Expect::Prefix("radio event routes matched SWI2 and RTC2"),
                Expect::Prefix("interrupts matched 4096"),
                Expect::Prefix("interrupts matched 7296"),
            ],
        )
    }

    /// The patched Embassy build, formerly `tools/trial/bounded/build.sh`.
    fn bounded_build(&self, rc: bool) -> Result<()> {
        self.bounded_controller(rc, "dygma/defy")
    }

    fn bounded_controller(&self, rc: bool, keyboard: &str) -> Result<()> {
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
        copy_workspace(root, &work)?;
        let mut manifest = fs::OpenOptions::new()
            .append(true)
            .open(work.join("Cargo.toml"))?;
        manifest.write_all(b"\n[patch.crates-io]\nembassy-nrf = { path = \"hal\" }\n")?;
        edit(
            &work.join("firmware/dygma/defy/neuron-wireless/src/main.rs"),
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
        if let Some(packages) = &self.o.paged_trial {
            let status = Command::new("python3")
                .arg("-B")
                .arg(root.join("firmware/dygma/defy/rp2040/layout/controller.py"))
                .arg(&work)
                .arg("--paged-trial")
                .arg(packages.canonicalize()?)
                .current_dir(root)
                .status()?;
            if !status.success() {
                return Err("paged trial catalogue rejected".into());
            }
        }
        let elf = self.link_controller(&work, rc, keyboard, self.o.paged_trial.is_some())?;
        if self.o.paged_trial.is_some() {
            let hashes = if work.join("scanner.dock").try_exists()? {
                81
            } else {
                72
            };
            verify_recovery_catalogue(&work, &elf, hashes)?;
            cargo(
                root,
                &[
                    "run",
                    "--quiet",
                    "-p",
                    "neuron-inspect",
                    "--features",
                    "half-recovery",
                    "--bin",
                    "half-recovery",
                    "--",
                    "--paged-right",
                    work.to_str().ok_or("invalid trial directory")?,
                    if self.dock_gateway() { "dock" } else { "wired" },
                ],
                &[],
            )?;
            if crate::image::application_image(&fs::read(&elf)?)?.len() > 0x52000 - 0x2e000 {
                return Err("temporary recovery application exceeds reserved region".into());
            }
        }
        self.record_controller(elf, rc)
    }

    fn link_controller(
        &self,
        work: &Path,
        rc: bool,
        keyboard: &str,
        paged: bool,
    ) -> Result<PathBuf> {
        let mut features = String::from("dygma-neuron-wireless/device");
        if paged {
            features.push_str(",dygma-neuron-wireless/paged-recovery");
            if self.o.half == Some(HalfDiagnostic::Recovery) || self.o.paged_trial.is_some() {
                features.push_str(",dygma-neuron-wireless/key-confirm");
            }
        }
        if self.o.spi() || rc {
            features.push_str(",dygma-neuron-wireless/spi-diagnostics");
        }
        if self.o.settings_diagnostics {
            features.push_str(",dygma-neuron-wireless/settings-diagnostics");
        }
        if self.o.first_save {
            features.push_str(",dygma-neuron-wireless/first-save");
        }
        if self.o.keyhoarder_survey {
            features.push_str(
                ",dygma-neuron-wireless/keyhoarder-survey,dygma-neuron-wireless/key-confirm",
            );
        }
        if self.o.stock_survey {
            features.push_str(",dygma-neuron-wireless/half-capture");
        }
        if let Some(half) = self.o.half {
            features.push_str(match half {
                HalfDiagnostic::Probe => ",dygma-neuron-wireless/half-probe",
                HalfDiagnostic::Capture => ",dygma-neuron-wireless/half-capture",
                HalfDiagnostic::RadioTrial if self.o.rf == Some(RfBuild::Continuous) => {
                    ",dygma-neuron-wireless/rf-controller,dygma-neuron-wireless/rf-typing-trial"
                }
                HalfDiagnostic::RadioTrial if self.o.rf == Some(RfBuild::Runtime) => {
                    ",dygma-neuron-wireless/rf-runtime"
                }
                HalfDiagnostic::RadioTrial if self.o.ble_config && self.o.dock_check => {
                    ",dygma-neuron-wireless/powered-dock,dygma-neuron-wireless/ble-config"
                }
                HalfDiagnostic::RadioTrial if self.o.ble_config => {
                    ",dygma-neuron-wireless/radio-trial,dygma-neuron-wireless/ble-config"
                }
                HalfDiagnostic::RadioTrial if self.o.dock_check => {
                    ",dygma-neuron-wireless/dock-runtime"
                }
                HalfDiagnostic::RadioTrial if self.o.rf == Some(RfBuild::Combined) => {
                    ",dygma-neuron-wireless/rf-controller"
                }
                HalfDiagnostic::RadioTrial if self.o.rf == Some(RfBuild::Timed) => {
                    ",dygma-neuron-wireless/rf-typing-trial"
                }
                HalfDiagnostic::RadioTrial => ",dygma-neuron-wireless/radio-trial",
                HalfDiagnostic::Recovery | HalfDiagnostic::RecoveryUpdate => {
                    ",dygma-neuron-wireless/half-recovery"
                }
            });
        }
        if self.o.battery_trace {
            features.push_str(",dygma-neuron-wireless/battery-trace");
        }
        if self.o.n2_reboot || rc {
            features.push_str(",dygma-neuron-wireless/n2-reboot");
        }
        let manifest_path = work.join("Cargo.toml").display().to_string();
        let mut args = vec!["--manifest-path", &manifest_path, "--features", &features];
        if self.o.half == Some(HalfDiagnostic::RadioTrial) {
            args.extend([
                "--config",
                RADIO_SIZE,
                "--config",
                r#"profile.release.package.usb-composite.opt-level="z""#,
                "--config",
                r#"profile.release.package.keyboard-engine.opt-level="z""#,
            ]);
        }
        if self.o.ble_config && self.o.dock_check {
            args.extend([
                "--config",
                r#"profile.release.package.dygma-split-link.opt-level="z""#,
                "--config",
                r#"profile.release.package.dygma-connection.opt-level="z""#,
            ]);
        }
        self.build_neuron_for(&work.join("target"), &args, keyboard)?;
        let elf = work
            .join("target")
            .join(TARGET)
            .join("release/dygma-neuron-wireless");
        Ok(elf)
    }

    fn record_controller(&self, elf: PathBuf, rc: bool) -> Result<()> {
        fs::copy(&elf, self.p("candidate.elf"))?;
        fs::write(
            self.p("bounded.bin"),
            crate::image::application_image(&fs::read(&elf)?)?,
        )?;
        let mut symbols = symbols_rs(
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
        )?;
        if rc || self.o.rc_trial {
            let mailbox = if self.o.half == Some(HalfDiagnostic::RadioTrial) {
                let address = crate::harness::symbol(&elf, "RADIO_MAILBOX")?;
                let first = crate::harness::symbol(&elf, "__suninit")?;
                let end = crate::harness::symbol(&elf, "__euninit")?;
                if address < first || address + 24 > end || end > 0x2002_0000 {
                    return Err("radio mailbox does not fit retained RAM".into());
                }
                if matches!(self.o.rf, Some(RfBuild::Timed | RfBuild::Continuous)) {
                    if crate::image::application_image(&fs::read(&elf)?)?.len() > 0x24000 {
                        return Err("RF typing trial exceeds the reserved region".into());
                    }
                    stack::check_rf(&elf)?;
                } else if self.o.dock_check && self.o.ble_config {
                    stack::check_dock_config(&elf)?;
                } else {
                    stack::check(&elf)?;
                }
                address
            } else {
                0
            };
            symbols.push_str(&format!("const RADIO_MAIL:usize={mailbox:#x};\n"));
        }
        fs::write(self.p("bounded.rs"), symbols)?;
        Ok(())
    }
}

pub fn web_controller(root: &Path, keyboard: &str, release_run: Option<u64>) -> Result<Vec<u8>> {
    let trial = controller(root, "web-controller", release_run)?;
    trial.bounded_controller(false, keyboard)?;
    Ok(fs::read(trial.p("bounded.bin"))?)
}

fn controller(root: &Path, name: &str, release_run: Option<u64>) -> Result<Trial> {
    Ok(Trial {
        root: root.to_owned(),
        out: fresh(root, name)?,
        o: Options {
            release_run,
            rc_trial: true,
            n2_reboot: true,
            first_save: true,
            settings_diagnostics: true,
            half: Some(HalfDiagnostic::RadioTrial),
            ..Default::default()
        },
    })
}

#[derive(PartialEq)]
pub enum ScannerCheck {
    Size,
    Replay,
    Monitor,
    DockCatalogue,
}

fn verify_recovery_catalogue(work: &Path, elf: &Path, digests: usize) -> Result<()> {
    let expected = fs::read(work.join("catalogue.sha256"))?;

    let image = flash_image(&fs::read(elf)?)?;
    if expected.len() != digests * 32
        || !expected
            .as_chunks::<32>()
            .0
            .iter()
            .all(|digest| image.windows(32).any(|bytes| bytes == digest))
    {
        return Err("missing recovery digest in linked application".into());
    }
    Ok(())
}

pub fn dock_scanner(root: &Path) -> Result<()> {
    let target = "thumbv6m-none-eabi";
    let out = thumb_dir(root);
    for (features, limit) in [
        ("dock-budget", 7 * 4096),
        ("dock-budget,mixed-budget", 13 * 4096),
    ] {
        println!("Measuring {features} for offline tests only");
        let board = crate::firmware::controller_command(root)
            .env("RUSTFLAGS", "-Zemit-stack-sizes")
            .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "z")
            .args([
                "--offline",
                "-p",
                "defy-half",
                "--bin",
                "half-budget",
                "--features",
                features,
                "--target",
                target,
                "--target-dir",
            ])
            .arg(&out)
            .status()?;
        if !board.success() {
            return Err("dock board build failed".into());
        }
        let measured = Command::new("python3")
            .arg("-B")
            .arg(root.join("firmware/dygma/defy/rp2040/layout/check.py"))
            .arg("--budget")
            .arg(out.join(target).join("release/half-budget"))
            .arg(limit.to_string())
            .status()?;
        if !measured.success() {
            return Err("dock board exceeds scanner budget".into());
        }
    }
    println!(
        "Combined measurement exceeds the ten page recovery catalogue. No scanner installer generated."
    );
    let status = crate::firmware::controller_command(root)
        .args([
            "--offline",
            "-p",
            "defy-half",
            "--bin",
            "dock-guest",
            "--features",
            "dock-replay",
            "--target",
            target,
            "--target-dir",
        ])
        .arg(&out)
        .status()?;
    if !status.success() {
        return Err("dock scanner guest build failed".into());
    }
    Guest {
        machine: "microbit",
        kernel: &out.join(target).join("release/dock-guest"),
        loads: vec![],
        extra: vec![],
        timeout: Duration::from_secs(5),
        semihosting: true,
    }
    .run()?;
    println!(
        "Cortex M0 dock scanner passed both orientations, clock wrap, blocked transfers, loss and reconnection."
    );
    Ok(())
}

pub fn scanner_budget(root: &Path, mode: ScannerCheck) -> Result<()> {
    let dock = mode == ScannerCheck::DockCatalogue;
    let mut trial = controller(
        root,
        if dock {
            "dock-catalogue"
        } else {
            "scanner-budget"
        },
        None,
    )?;
    trial.bounded_controller(false, "dygma/defy")?;
    let work = trial.p("clock-build");
    let measure = |elf: &Path| -> Result<(usize, u64)> {
        let bytes = crate::image::application_image(&fs::read(elf)?)?.len();
        let end = crate::harness::symbol(elf, "__euninit")?;
        Ok((bytes, end - 0x2000_9400))
    };
    let before = measure(&trial.p("candidate.elf"))?;
    println!("Standard controller (flash, static RAM): {before:?}");
    let status = Command::new("python3")
        .arg("-B")
        .arg(root.join("firmware/dygma/defy/rp2040/layout/controller.py"))
        .arg(&work)
        .args((mode == ScannerCheck::Monitor).then_some("--monitor"))
        .args(dock.then_some("--dock-catalogue"))
        .current_dir(root)
        .status()?;
    if !status.success() {
        return Err("scanner catalogue generation failed".into());
    }
    let elf = trial.link_controller(&work, false, "dygma/defy", true)?;
    let verify_catalogue = |elf: &Path| {
        verify_recovery_catalogue(
            &work,
            elf,
            if dock {
                81
            } else if mode == ScannerCheck::Monitor {
                72
            } else {
                48
            },
        )
    };
    verify_catalogue(&elf)?;
    let after = measure(&elf)?;
    let main_frame = stack::check(&elf)?;
    println!("With scanner catalogue (flash, static RAM): {after:?}");
    if mode == ScannerCheck::Monitor {
        scanner::startup(root, &work)?;
    }
    if mode != ScannerCheck::Size {
        scanner::run(
            &trial,
            &work,
            crate::harness::symbol(&elf, "__euninit")?.try_into()?,
            main_frame,
            mode == ScannerCheck::Monitor || dock,
            dock,
        )?;
    }
    if mode == ScannerCheck::Monitor || dock {
        fs::copy(&elf, work.join("scanner-radio-measurement.elf"))?;
        trial.o.half = Some(HalfDiagnostic::Recovery);
        let recovery = trial.link_controller(&work, false, "dygma/defy", true)?;
        verify_catalogue(&recovery)?;
        let size = measure(&recovery)?;
        let available = 0x52000usize - 0x2e000;
        let spare = available
            .checked_sub(size.0)
            .ok_or("wired recovery exceeds application boundary")?;
        println!("Wired recovery measurement (flash, static RAM): {size:?}, {spare} bytes spare");
    }
    Ok(())
}

fn fresh(root: &Path, name: &str) -> Result<PathBuf> {
    let out = scratch(root, name);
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
    if o.rf_check {
        let trial = Trial {
            root: root.to_path_buf(),
            out: fresh(
                root,
                if o.battery_trace {
                    "dock-battery-check"
                } else if o.dock_recovery {
                    "dock-recovery-check"
                } else if o.ble_config && o.dock_check {
                    "dock-config-check"
                } else if o.ble_config {
                    "ble-config-check"
                } else if o.dock_check {
                    "dock-check"
                } else if o.rf == Some(RfBuild::Runtime) {
                    "rf-runtime-check"
                } else {
                    "rf-controller-check"
                },
            )?,
            o,
        };
        trial.bounded_build(false)?;
        let app = neuron_inspect::inspect_application(&fs::read(trial.p("candidate.elf"))?)?;
        if app != fs::read(trial.p("bounded.bin"))? {
            return Err("RF controller image differs from loader input".into());
        }
        let end = neuron_inspect::APP + app.len().next_multiple_of(4096);
        if end > 0x53000 {
            if trial.o.rf == Some(RfBuild::Runtime) {
                return Err("RF runtime exceeds the stock 2.6.0 rollback range".into());
            }
            println!("Returning to a shorter image must erase through {end:#x}.");
        }
        println!(
            "Offline RF and Bluetooth controller uses {} application bytes. Erase end {end:#x}. No installer generated.",
            app.len()
        );
        if trial.o.dock_check {
            dock_scanner(root)?;
            let work = trial.p("clock-build");
            let status = Command::new("python3")
                .arg("-B")
                .arg(root.join("firmware/dygma/defy/rp2040/layout/controller.py"))
                .arg(&work)
                .arg("--dock")
                .current_dir(root)
                .status()?;
            if !status.success() {
                return Err("sealed dock scanner build failed".into());
            }
        }
        if trial.o.ble_config || trial.o.dock_check {
            trial.radio_guest()?;
        }
        if trial.o.dock_recovery || (trial.o.ble_config && !trial.o.dock_check) {
            let image = stock(root)?;
            fs::write(trial.p("stock.bin"), &image)?;
            fs::write(trial.p("rf.bin"), &image[..0x2e000 - 0x27000])?;
            fs::write(trial.p("application.bin"), app)?;
            fs::write(
                trial.p("symbols.rs"),
                symbols_rs(
                    &trial.p("candidate.elf"),
                    &["main", "__sdata", "__edata", "__sidata", "__sbss", "__ebss"],
                )?,
            )?;
            trial.loader()?;
        }
        return Ok(());
    }
    if o.half.is_some() && !o.first_save {
        return Err("half diagnostics require --first-save".into());
    }
    if o.round_trip() && !o.upgrade && !o.uses_bluetooth_baseline() {
        return Err("capture and recovery require --upgrade".into());
    }
    if o.rc_trial && !o.stock_survey && (!o.candidate || !o.n2_reboot || !o.spi()) {
        return Err("--rc-trial requires --candidate --n2-reboot --spi-diagnostics".into());
    }
    std::env::var_os("DYGMA_BACKUP").ok_or("Set DYGMA_BACKUP to the local Bazecor export")?;
    if o.first_save
        && ((o.review.is_none() && !o.upgrade) || !o.rc_trial || !o.settings_diagnostics)
    {
        return Err(
            "--first-save requires --upgrade or --review-sha256, plus --rc-trial and --settings-diagnostics".into(),
        );
    }
    if o.upgrade && (!o.first_save || o.review.is_some()) {
        return Err("--upgrade requires --first-save and takes no review pin".into());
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
    if matches!(
        trial.o.rf,
        None | Some(RfBuild::Runtime | RfBuild::Combined)
    ) && trial.o.half == Some(HalfDiagnostic::RadioTrial)
    {
        trial.radio_guest()?;
    }
    let elf = if trial.o.candidate {
        trial.bounded_build(false)?;
        trial.p("candidate.elf")
    } else {
        trial.build_neuron(
            &thumb_dir(root),
            &["--features", "dygma-neuron-wireless/device"],
        )?;
        thumb_dir(root)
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
    let application = crate::image::application_image(&fs::read(&elf)?)?;
    fs::write(trial.p("application.bin"), &application)?;
    let digest = text
        .lines()
        .find_map(|l| l.strip_prefix("Application SHA256 "))
        .ok_or("inspection lacks the application digest")?
        .to_string();
    if let Some(review) = &trial.o.review
        && trial.o.first_save
        && !trial.o.upgrade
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
        if trial.o.rf == Some(RfBuild::Combined) && full.contains(&"--elf") {
            full.push("--rehearse-return");
        }
        cargo(root, &full, &[])?;
    }
    if trial.o.historical {
        trial.loader()?;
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
        ])
        .output()?;
    let out = String::from_utf8_lossy(&tests.stdout);
    print!("{out}");
    if !out
        .lines()
        .any(|l| l.starts_with("test result: ok. 1 passed;"))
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
        manifest.push_str(&trial.o.confirmation_flags());
        if trial.o.paged_trial.is_some() {
            manifest.push_str("Temporary wired scanner recovery. Volatile settings. Physical confirmation required. Restore the verified prior application after use.\n");
        }
        if trial.o.keyhoarder_survey {
            manifest.push_str("KeyHoarder pairing survey. Volatile settings and key confirmed loader entry. No scanner writer.\n");
        }
        if trial.o.stock_survey {
            manifest.push_str("Stock pairing survey. No settings writer or software loader entry. Return requires the recovery button. Use the guarded survey installer only after independent review.\n");
        }
        match trial.o.half {
            Some(HalfDiagnostic::RadioTrial) if trial.o.rf == Some(RfBuild::Combined) => manifest.push_str("Offline RF, Bluetooth and scanner servicing rehearsal. Returns clear the installed image extent.\n"),
            Some(HalfDiagnostic::RadioTrial) if trial.o.rf == Some(RfBuild::Runtime) => manifest.push_str("Offline RF and Bluetooth rehearsal. Scanner servicing needs the separate recovery application.\n"),
            Some(HalfDiagnostic::RadioTrial) if trial.o.rf == Some(RfBuild::Continuous) => manifest.push_str("Offline continuous RF rehearsal. No Bluetooth or scanner writes.\n"),
            Some(HalfDiagnostic::RadioTrial) if trial.o.rf == Some(RfBuild::Timed) => manifest.push_str("Offline RF typing rehearsal. No Bluetooth or scanner writes.\n"),
            Some(HalfDiagnostic::RadioTrial) => manifest.push_str("Wired by default. RF or Bluetooth diagnostics require a separate request. Both scanner recovery paths remain available.\n"),
            Some(HalfDiagnostic::Probe) => manifest.push_str("Half loader probe enabled. Resets both halves on startup.\n"),
            Some(HalfDiagnostic::Capture) => manifest.push_str("Stock capture enabled. Waits for a host before resetting either half. No half flash writer.\n"),
            Some(HalfDiagnostic::Recovery | HalfDiagnostic::RecoveryUpdate) => manifest.push_str("HID starts immediately. Right scanner recovery requires the left key and a separate request for writes to 0x5000..0x9000 on 0x5b.\n"),
            None => (),
        }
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
pub fn rc(root: &Path, half: Option<HalfDiagnostic>) -> Result<()> {
    let o = Options {
        n2_reboot: true,
        spi_diagnostics: Some(true),
        half,
        first_save: half.is_some(),
        settings_diagnostics: half.is_some(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rf_typing_round_trip_uses_the_bluetooth_baseline() {
        let opts = Options::parse(&["--rf-typing-trial"]).unwrap();
        assert!(
            opts.rf == Some(RfBuild::Timed) && opts.round_trip() && opts.uses_bluetooth_baseline()
        );
        for (arg, check) in [("--rf-runtime-check", true), ("--rf-runtime-trial", false)] {
            let runtime = Options::parse(&[arg]).unwrap();
            assert_eq!(runtime.rf, Some(RfBuild::Runtime));
            assert_eq!(runtime.rf_check, check);
            assert!(runtime.uses_bluetooth_baseline() && runtime.round_trip());
            assert!(Options::parse(&[arg, "--upgrade"]).is_err());
        }
        let integrated = Options::parse(&["--rf-controller-trial"]).unwrap();
        assert_eq!(integrated.rf, Some(RfBuild::Combined));
        assert!(!integrated.rf_check && integrated.round_trip());
        let battery = Options::parse(&["--dock-battery-check"]).unwrap();
        assert!(battery.battery_trace && battery.dock_recovery && battery.rf_check);
        assert!(Options::parse(&["--dock-battery-check", "--upgrade"]).is_err());
        let recovery = Options::parse(&["--dock-recovery-check"]).unwrap();
        assert!(!recovery.battery_trace);
        assert!(
            recovery.dock_recovery
                && recovery.ble_config
                && recovery.bounded_clocks
                && recovery.dock_check
                && recovery.rf_check
                && recovery.round_trip()
        );
        assert!(Options::parse(&["--dock-recovery-check", "--upgrade"]).is_err());
        let combined = Options::parse(&["--dock-config-check"]).unwrap();
        assert!(combined.rf_check && combined.ble_config && combined.dock_check);
        assert!(!combined.dock_recovery && !combined.bounded_clocks);
        assert!(Options::parse(&["--dock-config-check", "--upgrade"]).is_err());
        let dock = Options::parse(&["--dock-check"]).unwrap();
        assert!(!dock.dock_recovery);
        assert!(dock.rf_check && dock.dock_check && dock.rf == Some(RfBuild::Combined));
        assert!(Options::parse(&["--dock-check", "--upgrade"]).is_err());
        let check = Options::parse(&["--rf-controller-check"]).unwrap();
        assert!(check.rf == Some(RfBuild::Combined) && check.spi());
        let continuous = Options::parse(&["--rf-only-trial"]).unwrap();
        assert!(continuous.rf == Some(RfBuild::Continuous));
        assert!(continuous.round_trip() && continuous.uses_bluetooth_baseline());
        assert!(Options::parse(&["--rf-only-trial", "--upgrade"]).is_err());
        assert!(Options::parse(&["--rf-controller-check", "--upgrade"]).is_err());
        assert!(opts.first_save && opts.upgrade && opts.n2_reboot && opts.spi());
        assert_eq!(opts.half, Some(HalfDiagnostic::RadioTrial));
        assert!(Options::parse(&["--rf-typing-trial", "--radio-trial"]).is_err());
    }

    #[test]
    fn paged_trial_is_standalone() {
        let opts = Options::parse(&["--paged-trial", "packages"]).unwrap();
        assert!(
            opts.round_trip()
                && opts.historical
                && opts.rc_trial
                && opts.n2_reboot
                && opts.candidate
        );
        assert!(!opts.first_save && !opts.settings_diagnostics && opts.half.is_none());
        assert_eq!(
            opts.confirmation_flags(),
            "First save (1 enabled, 0 disabled) 0\nKey confirmation (1 enabled, 0 disabled) 1\n"
        );
        assert!(Options::parse(&["--paged-trial"]).is_err());
        assert!(Options::parse(&["--paged-trial", "packages", "--first-save"]).is_err());
    }

    #[test]
    fn keyhoarder_survey_returns_to_the_prior_controller() {
        let opts = Options::parse(&["--keyhoarder-survey"]).unwrap();
        assert!(opts.keyhoarder_survey && opts.round_trip() && opts.historical);
        assert!(opts.n2_reboot && opts.spi() && opts.rc_trial && opts.candidate);
        assert!(!opts.stock_survey && !opts.first_save && !opts.settings_diagnostics);
        for arg in [
            "--first-save",
            "--half-recovery",
            "--pairing-survey",
            "--upgrade",
        ] {
            assert!(Options::parse(&["--keyhoarder-survey", arg]).is_err());
        }
    }

    #[test]
    fn stock_survey_is_a_standalone_volatile_trial() {
        let opts = Options::parse(&["--pairing-survey"]).unwrap();
        assert!(opts.stock_survey && opts.historical && opts.candidate && opts.rc_trial);
        assert!(
            !opts.n2_reboot && !opts.first_save && !opts.settings_diagnostics && !opts.round_trip()
        );
        for arg in [
            "--upgrade",
            "--first-save",
            "--half-recovery",
            "--n2-reboot",
        ] {
            assert!(Options::parse(&["--pairing-survey", arg]).is_err());
        }
    }

    #[test]
    fn stock_capture_requires_a_single_diagnostic_and_an_upgrade() {
        for flags in [
            &["--half-capture", "--half-probe"][..],
            &["--half-probe", "--half-capture"],
            &["--half-capture", "--half-capture"],
        ] {
            assert!(Options::parse(flags).is_err());
        }
        let opts = Options::parse(&["--half-capture", "--first-save"]).unwrap();
        assert_eq!(opts.half, Some(HalfDiagnostic::Capture));
        assert!(
            run(Path::new("."), opts)
                .unwrap_err()
                .to_string()
                .contains("--upgrade")
        );
    }
}
