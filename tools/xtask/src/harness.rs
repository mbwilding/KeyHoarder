//! Shared steps for the QEMU suites: offline Cargo builds, pinned inputs, guest runs and expected output.

use crate::Result;
use object::{Object, ObjectSection, ObjectSymbol};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const TARGET: &str = "thumbv7em-none-eabihf";
pub const RELEASE: &str =
    "official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex";
pub const RELEASE_SHA256: &str = "786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678";

pub fn sha256(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

pub fn pinned(path: &Path, digest: &str) -> Result<Vec<u8>> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if sha256(&data) != digest {
        return Err(format!("{} differs from its pinned SHA256", path.display()).into());
    }
    Ok(data)
}

/// The stock release decoded from `0x27000`, as `objcopy -I ihex -O binary` produced it.
pub fn stock(root: &Path) -> Result<Vec<u8>> {
    let text = String::from_utf8(pinned(&root.join(RELEASE), RELEASE_SHA256)?)?;
    neuron_inspect::decode(&text, 0x8_0000)
}

/// The job name `cargo xtask all` gives each suite so concurrent suites never share build or output paths.
pub fn job() -> Option<String> {
    std::env::var("XTASK_JOB").ok().filter(|j| !j.is_empty())
}

fn job_root(root: &Path, job: &str) -> PathBuf {
    root.join("target/xtask/jobs").join(job)
}

/// Target directory for Thumb builds. Host builds keep the shared `target/`.
pub fn thumb_dir(root: &Path) -> PathBuf {
    match job() {
        Some(job) => job_root(root, &job).join("build"),
        None => root.join("target"),
    }
}

/// A scratch directory under `target/scratch`, or under the job when running in parallel.
pub fn scratch(root: &Path, name: &str) -> PathBuf {
    match job() {
        Some(job) => job_root(root, &job).join("scratch").join(name),
        None => root.join("target/scratch").join(name),
    }
}

pub fn cargo(root: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Result<()> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    let split = args.iter().position(|a| *a == "--").unwrap_or(args.len());
    command
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .args(&args[..split])
        .args(["--locked", "--offline"]);
    let own_dir = args[..split]
        .iter()
        .any(|a| *a == "--target-dir" || *a == "--manifest-path");
    if job().is_some() && !own_dir && args[..split].contains(&"--target") {
        command.arg("--target-dir").arg(thumb_dir(root));
    }
    command.args(&args[split..]);
    for (key, value) in env {
        command.env(key, value);
    }
    let status = command.status()?;
    if !status.success() {
        return Err(format!("cargo {} failed", args.join(" ")).into());
    }
    Ok(())
}

pub fn section(elf: &Path, name: &str) -> Result<Vec<u8>> {
    let data = fs::read(elf)?;
    let file = object::File::parse(&*data)?;
    let section = file
        .section_by_name(name)
        .ok_or_else(|| format!("{} has no {name}", elf.display()))?;
    Ok(section.data()?.to_vec())
}

pub fn symbol(elf: &Path, name: &str) -> Result<u64> {
    let data = fs::read(elf)?;
    let file = object::File::parse(&*data)?;
    file.symbols()
        .find(|s| s.name() == Ok(name))
        .map(|s| s.address())
        .ok_or_else(|| format!("{} has no symbol {name}", elf.display()).into())
}

pub enum Load<'a> {
    File(&'a Path, u32),
    Owned(PathBuf, u32),
    Word(u32, u32),
}

pub struct Guest<'a> {
    pub machine: &'a str,
    pub kernel: &'a Path,
    pub loads: Vec<Load<'a>>,
    pub extra: Vec<String>,
    pub timeout: Duration,
    pub semihosting: bool,
}

fn qemu() -> PathBuf {
    std::env::var_os("QEMU_SYSTEM_ARM")
        .map(PathBuf::from)
        .unwrap_or_else(|| "qemu-system-arm".into())
}

impl Guest<'_> {
    /// Runs the guest and returns its semihosting output. Fails on a non zero exit or timeout.
    pub fn run(&self) -> Result<String> {
        self.run_into(None)
    }

    /// Runs the guest with its standard output piped into `consumer`, which must succeed.
    pub fn run_into(&self, consumer: Option<&mut Command>) -> Result<String> {
        let mut command = Command::new(qemu());
        command.args([
            "-machine",
            self.machine,
            "-nographic",
            "-monitor",
            "none",
            "-serial",
            "none",
            "-nic",
            "none",
            "-no-reboot",
        ]);
        command.arg("-kernel").arg(self.kernel);
        for load in &self.loads {
            command.arg("-device").arg(match load {
                Load::File(path, addr) => {
                    format!("loader,file={},addr={addr:#x},force-raw=on", path.display())
                }
                Load::Owned(path, addr) => {
                    format!("loader,file={},addr={addr:#x},force-raw=on", path.display())
                }
                Load::Word(addr, value) => format!("loader,addr={addr:#x},data={value},data-len=4"),
            });
        }
        command.args(&self.extra);
        if self.semihosting {
            command.args(["-semihosting-config", "enable=on,target=native"]);
        }
        command
            .stdout(if consumer.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let mut reader_child = match consumer {
            Some(consumer) => Some(consumer.stdin(child.stdout.take().unwrap()).spawn()?),
            None => None,
        };
        let mut stderr = child.stderr.take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        let scale = std::env::var("XTASK_TIMEOUT_SCALE")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .max(1);
        let deadline = Instant::now() + self.timeout * scale;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break Some(status);
            }
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let text = reader.join().unwrap_or_default();
        if let Some(mut consumer) = reader_child.take()
            && !consumer.wait()?.success()
        {
            return Err(format!("{text}trace consumer failed").into());
        }
        match status {
            Some(status) if status.success() => Ok(text),
            Some(status) => Err(format!("{text}guest exited with {status}").into()),
            None => Err(format!("{text}guest timed out after {:?}", self.timeout * scale).into()),
        }
    }
}

pub enum Expect<'a> {
    Line(&'a str),
    Prefix(&'a str),
}

pub fn check(output: &str, expected: &[Expect<'_>]) -> Result<()> {
    let missing: Vec<&str> = expected
        .iter()
        .filter_map(|e| match e {
            Expect::Line(line) => (!output.lines().any(|l| l == *line)).then_some(*line),
            Expect::Prefix(prefix) => {
                (!output.lines().any(|l| l.starts_with(prefix))).then_some(*prefix)
            }
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    for line in &missing {
        eprintln!("missing: {line}");
    }
    Err(format!("{} expected lines missing", missing.len()).into())
}

pub fn out_dir(root: &Path, name: &str) -> Result<PathBuf> {
    let dir = match job() {
        Some(job) => job_root(root, &job).join("out").join(name),
        None => root.join("target").join(name),
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Applies `sed`'s `s/from/to/` (first match on each line) to `text`, optionally only between a line
/// containing `start` and the next line starting with `}`. Fails if nothing changed.
pub fn sed(text: &str, from: &str, to: &str, region: Option<&str>) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut inside = region.is_none();
    let mut changed = 0;
    for line in text.split_inclusive('\n') {
        if let Some(start) = region
            && line.contains(start)
        {
            inside = true;
        }
        if inside && line.contains(from) {
            out.push_str(&line.replacen(from, to, 1));
            changed += 1;
        } else {
            out.push_str(line);
        }
        if region.is_some()
            && inside
            && line.starts_with('}')
            && !line.contains(region.unwrap_or(""))
        {
            inside = false;
        }
    }
    if changed == 0 {
        return Err(format!("patch anchor not found: {from}").into());
    }
    Ok(out)
}

/// Inserts `insert` as a new line after each line containing `anchor`.
pub fn append_after(text: &str, anchor: &str, insert: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len() + insert.len());
    let mut changed = 0;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if line.contains(anchor) {
            out.push_str(insert);
            out.push('\n');
            changed += 1;
        }
    }
    if changed == 0 {
        return Err(format!("patch anchor not found: {anchor}").into());
    }
    Ok(out)
}

pub fn registry_crate(name: &str) -> Result<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cargo")
        });
    for entry in fs::read_dir(home.join("registry/src"))? {
        let candidate = entry?.path().join(name);
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Err(format!("{name} is not in the offline registry cache").into())
}

pub fn copy_workspace(root: &Path, out: &Path) -> Result<()> {
    for item in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(root.join(item), out.join(item))?;
    }
    for dir in [
        "apps/configurator",
        "keyboards",
        "firmware",
        "crates",
        "fixtures",
        "qemu",
        "tools/neuron-inspect",
        "tools/xtask",
        "tools/qemu-trace",
    ] {
        copy_tree(&root.join(dir), &out.join(dir))?;
    }
    Ok(())
}

pub fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub fn edit(path: &Path, change: impl FnOnce(&str) -> Result<String>) -> Result<()> {
    let text = fs::read_to_string(path)?;
    fs::write(path, change(&text)?)?;
    Ok(())
}

/// Replaces `from` with `to` once on each line containing `marker`, like `sed '/marker/s/from/to/'`.
pub fn sed_lines(text: &str, marker: &str, from: &str, to: &str) -> Result<String> {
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
