//! SPI rearm, registration and HID replays, formerly `tools/rearm/run.sh`.

use crate::{
    Result,
    harness::{
        Guest, Load, RELEASE, TARGET, cargo, copy_tree, edit, out_dir, pinned, registry_crate,
        section, stock,
    },
};
use object::{Object, ObjectSymbol};
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const KEYSCANNER_SHA256: &str = "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d";

#[derive(Default)]
pub struct Options {
    pub registration: bool,
    pub spi_diagnostics: bool,
    pub trace_expiry: bool,
    pub trace_stack: bool,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Self> {
        let mut options = Self::default();
        for arg in args {
            match *arg {
                "--registration" => options.registration = true,
                "--spi-diagnostics" => options.spi_diagnostics = true,
                "--trace-expiry" => options.trace_expiry = true,
                "--trace-stack" => options.trace_stack = true,
                other => return Err(format!("unknown rearm option {other}").into()),
            }
        }
        Ok(options)
    }
}

/// Replaces `from` with `to` once on each line containing `marker`, like `sed '/marker/s/from/to/'`.
fn sed_lines(text: &str, marker: &str, from: &str, to: &str) -> Result<String> {
    let mut changed = 0;
    let out: String = text
        .split_inclusive('\n')
        .map(|line| {
            if line.contains(marker) && line.contains(from) {
                changed += 1;
                line.replacen(from, to, 1)
            } else {
                line.to_owned()
            }
        })
        .collect();
    if changed == 0 {
        return Err(format!("no line with {marker} and {from}").into());
    }
    Ok(out)
}

struct Rearm {
    root: PathBuf,
    out: PathBuf,
    elf: PathBuf,
    pac: PathBuf,
    count: PathBuf,
}

impl Rearm {
    fn build(&self, features: &str, mixed: bool) -> Result<()> {
        let memory = self.root.join("qemu/rearm");
        let rustflags = OsString::from(format!("-L {}", memory.display()));
        let mixed_value = OsString::from("1");
        let mut env: Vec<(&str, &OsStr)> = vec![("RUSTFLAGS", &rustflags)];
        if mixed {
            env.push(("DEFY_MIXED_SUPERKEYS", &mixed_value));
        }
        let paths = format!("paths=['{}']", self.pac.display());
        let target_dir = self.out.display().to_string();
        cargo(
            &self.root,
            &[
                "build",
                "--release",
                "--target",
                TARGET,
                "--target-dir",
                &target_dir,
                "--config",
                &paths,
                "-p",
                "neuron-wireless",
                "--example",
                "rearm",
                "--features",
                features,
            ],
            &env,
        )?;
        fs::write(
            self.out.join("vectors.bin"),
            section(&self.elf, ".vector_table")?,
        )?;
        Ok(())
    }

    fn guest(&self, config: u32, extra: Vec<String>, seconds: u64, semihosting: bool) -> Guest<'_> {
        Guest {
            machine: "mps2-an386",
            kernel: &self.elf,
            loads: Vec::new(),
            extra,
            timeout: Duration::from_secs(seconds),
            semihosting,
        }
        .with(&self.out, config)
    }

    fn stack_symbols(&self) -> Result<PathBuf> {
        let data = fs::read(&self.elf)?;
        let file = object::File::parse(&*data)?;
        let mut lines = String::new();
        for (needle, name) in [
            ("5burst7profile5paint", "rearm::burst::profile::paint"),
            ("5burst7profile4peak", "rearm::burst::profile::peak"),
        ] {
            let symbol = file
                .symbols()
                .find(|s| s.name().is_ok_and(|n| n.contains(needle)))
                .ok_or_else(|| format!("missing symbol {name}"))?;
            lines.push_str(&format!("{:08x} T {name}\n", symbol.address()));
        }
        let path = self.out.join("symbols");
        fs::write(&path, lines)?;
        Ok(path)
    }

    fn run_case(&self, c: u32, o: &Options) -> Result<()> {
        let words = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let low = c & 4095;
        let mut trace = words(&[
            "-accel",
            "tcg,one-insn-per-tb=on",
            "-d",
            "in_asm,exec,nochain",
        ]);
        let mut semihosting = false;
        if c == 131 || c == 195 {
            trace = words(&["-accel", "tcg", "-d", "exec,nochain"]);
        }
        if low == 259 {
            trace = words(&["-accel", "tcg"]);
            semihosting = true;
        }
        let expiry = o.trace_expiry && low == 259 && (c >> 12) >= 44;
        if expiry {
            trace = words(&[
                "-accel",
                "tcg,one-insn-per-tb=on",
                "-d",
                "in_asm,exec,nochain",
            ]);
        }
        if low == 259 && (c >> 12) >= 56 {
            trace.extend(words(&["-icount", "shift=3,align=off,sleep=off"]));
        }
        let stderr = if expiry {
            let mut extra = trace.clone();
            extra.extend(words(&["-D", "/dev/stdout"]));
            let mut count = Command::new(&self.count);
            count.args(["--expiry", &(c >> 12).to_string()]);
            self.guest(c, extra, 120, semihosting)
                .run_into(Some(&mut count))?
        } else if o.trace_stack && c == 259 + (3 << 12) {
            let symbols = self.stack_symbols()?;
            let mut extra = trace.clone();
            extra.extend(words(&["-d", "cpu,nochain", "-D", "/dev/stdout"]));
            let mut count = Command::new(&self.count);
            count
                .arg("--stack")
                .arg(&symbols)
                .arg(self.out.join("vectors.bin"));
            self.guest(c, extra, 120, semihosting)
                .run_into(Some(&mut count))?
        } else {
            let mut extra = trace.clone();
            extra.push("-D".into());
            extra.push(self.out.join("log").display().to_string());
            self.guest(c, extra, 5, semihosting).run()?
        };
        if low == 259 {
            let wanted = ["drain ", "stall ", "policy ", "expiry ", "chord ", "retry "];
            if stderr.lines().any(|l| l.starts_with("failed "))
                || !stderr
                    .lines()
                    .any(|l| wanted.iter().any(|w| l.starts_with(w)))
            {
                eprint!("{stderr}");
                return Err(format!("rearm case {c} failed").into());
            }
            for line in stderr.lines() {
                if line.starts_with("stack ") || wanted.iter().any(|w| line.starts_with(w)) {
                    eprintln!("{line}");
                }
            }
        } else if c == 195 || c == 3 {
            let log = fs::read_to_string(self.out.join("log"))?;
            if !log
                .lines()
                .any(|l| l.starts_with("Trace ") && l.ends_with(" passed"))
            {
                return Err(format!("rearm case {c} trace did not pass").into());
            }
            eprintln!(
                "{}",
                if c == 195 {
                    "Stock HID retries, 242 reports in both release orders and partial overwrite passed"
                } else {
                    "DMA handoff passed"
                }
            );
        } else {
            let status = Command::new(&self.count)
                .arg(self.out.join("log"))
                .arg(c.to_string())
                .status()?;
            if !status.success() {
                return Err(format!("rearm case {c} counts failed").into());
            }
        }
        Ok(())
    }
}

trait WithCase<'a> {
    fn with(self, out: &'a Path, config: u32) -> Guest<'a>;
}

impl<'a> WithCase<'a> for Guest<'a> {
    fn with(mut self, out: &'a Path, config: u32) -> Guest<'a> {
        self.loads = vec![
            Load::Owned(out.join("vectors.bin"), 0),
            Load::Owned(out.join("stock.bin"), 0x27000),
            Load::Word(0x2000_1000, config),
        ];
        self
    }
}

pub fn run(root: &Path, o: &Options) -> Result<()> {
    let out = out_dir(root, "rearm")?;
    let mut image = stock(root)?;
    image[0x3c05c - 0x27000] = 0x20;
    image[0x3c074 - 0x27000..0x3c078 - 0x27000].copy_from_slice(&[0x00, 0x30, 0x00, 0x20]);
    fs::write(out.join("stock.bin"), &image)?;
    let pac = out.join("nrf-pac-0.4.0");
    if pac.exists() {
        fs::remove_dir_all(&pac)?;
    }
    copy_tree(&registry_crate("nrf-pac-0.4.0")?, &pac)?;
    let chip = pac.join("src/chips/nrf52833/pac.rs");
    edit(&chip, |t| {
        let t = sed_lines(t, "pub const RTC1:", "4001_1000", "2000_4000")?;
        let t = sed_lines(&t, "pub const P0:", "5000_", "2010_")?;
        let t = sed_lines(&t, "pub const P1:", "5000_", "2010_")?;
        let t = sed_lines(&t, "pub const SPIS1:", "4000_4000", "2000_2000")?;
        sed_lines(&t, "pub const SPIS2:", "4002_3000", "2000_3000")
    })?;
    cargo(
        root,
        &[
            "build",
            "--release",
            "-p",
            "qemu-trace",
            "--bin",
            "rearm-count",
        ],
        &[],
    )?;
    let rearm = Rearm {
        root: root.to_path_buf(),
        elf: out.join(TARGET).join("release/examples/rearm"),
        count: root.join("target/release/rearm-count"),
        pac,
        out: out.clone(),
    };
    if o.registration {
        let mut features = String::from("registration-replay");
        let mut cases: Vec<u32> = std::iter::once(0).chain((1..=1661).step_by(4)).collect();
        if o.spi_diagnostics {
            edit(&chip, |t| {
                sed_lines(t, "pub const CLOCK:", "4000_0000", "2000_6000")
            })?;
            features.push_str(",spi-diagnostics");
            cases.extend((1665..=2493).step_by(4));
            cases.push(2497);
        }
        let half = root.join(RELEASE).with_file_name("keyscanner.bin");
        pinned(&half, KEYSCANNER_SHA256)?;
        rearm.build(&features, false)?;
        for case in cases {
            let mut guest = rearm.guest(0x4000 + case, Vec::new(), 8, true);
            guest.loads.retain(|l| !matches!(l, Load::Word(..)));
            guest.loads.push(Load::Owned(half.clone(), 0x18_0000));
            guest.loads.push(Load::Word(0x2000_1000, 0x4000 + case));
            let log = guest.run()?;
            fs::write(out.join(format!("startup-{case}.log")), &log)?;
            print!("{log}");
            if !log
                .lines()
                .any(|l| l.starts_with(&format!("registration {case} passed")))
            {
                return Err(format!("registration {case} did not pass").into());
            }
        }
        if o.spi_diagnostics {
            let capture = out.join("startup-2497.log").into_os_string();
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
                    "flash_tests::qemu_spi_diagnostics",
                    "--nocapture",
                ],
                &[("SPI_CAPTURE", &capture)],
            )?;
        }
        return Ok(());
    }
    println!("driver slots sockets load first second resume");
    for features in [
        "device",
        "rearm-interrupt",
        "rearm-recovery",
        "rearm-tracked",
    ] {
        rearm.build(features, true)?;
        if features == "rearm-recovery" || features == "rearm-tracked" {
            if features == "rearm-tracked" {
                for id in 44..=453 {
                    rearm.run_case(259 + (id << 12), o)?;
                }
            }
            for id in 13..=43 {
                rearm.run_case(259 + (id << 12), o)?;
            }
            continue;
        }
        if features == "device" {
            for id in 0..=43 {
                rearm.run_case(259 + (id << 12), o)?;
            }
            rearm.run_case(195, o)?;
        }
        for c in [131, 67, 3] {
            rearm.run_case(c, o)?;
        }
        let modes: &[u32] = if features == "rearm-interrupt" {
            &[2]
        } else {
            &[0, 1]
        };
        for &mode in modes {
            for slots in [0, 1, 4] {
                for ports in [0, 16, 4] {
                    let config = slots << 8 | ports | mode;
                    rearm.run_case(config, o)?;
                    if ports == 4 {
                        rearm.run_case(config | 8, o)?;
                    }
                    if ports == 4 && mode == 0 {
                        rearm.run_case(config | 32, o)?;
                    }
                }
            }
        }
    }
    Ok(())
}
