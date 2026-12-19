//! The settings journal and volume replays, formerly `tools/rearm/journal.sh`.

use crate::{
    Result,
    harness::{Expect, Guest, Load, TARGET, cargo, check, out_dir, section, symbol},
};
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[derive(Default)]
pub struct Options {
    pub n2: bool,
    pub volume: bool,
    pub stagger: bool,
    pub compare: bool,
    pub trace: bool,
    pub stack: bool,
    pub parts: bool,
    pub split: bool,
    pub mode: bool,
    pub later: bool,
    pub cuts: Option<String>,
    pub trace_stack: bool,
}

impl Options {
    pub fn parse(args: &[&str]) -> Result<Self> {
        let mut options = Self::default();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match *arg {
                "--n2" => options.n2 = true,
                "--volume" => options.volume = true,
                "--stagger" => options.stagger = true,
                "--compare" => options.compare = true,
                "--trace" => options.trace = true,
                "--stack" => options.stack = true,
                "--parts" => options.parts = true,
                "--split" => options.split = true,
                "--mode" => options.mode = true,
                "--later" => options.later = true,
                "--trace-stack" => options.trace_stack = true,
                "--cuts" => {
                    options.cuts = Some(
                        iter.next()
                            .ok_or("--cuts needs 1, edit or repeat")?
                            .to_string(),
                    )
                }
                other => return Err(format!("unknown journal option {other}").into()),
            }
        }
        Ok(options)
    }
}

struct Env(Vec<(&'static str, OsString)>);

impl Env {
    fn set(&mut self, key: &'static str, value: &str) {
        self.0.retain(|(k, _)| *k != key);
        self.0.push((key, value.into()));
    }
    fn unset(&mut self, key: &str) {
        self.0.retain(|(k, _)| *k != key);
    }
    fn pairs(&self) -> Vec<(&str, &OsStr)> {
        self.0.iter().map(|(k, v)| (*k, v.as_os_str())).collect()
    }
}

struct Journal<'a> {
    root: &'a Path,
    out: PathBuf,
    elf: PathBuf,
    vectors: PathBuf,
    features: &'static str,
}

impl Journal<'_> {
    fn build(&self, env: &Env) -> Result<()> {
        cargo(
            self.root,
            &[
                "build",
                "--release",
                "-p",
                "dygma-neuron-wireless",
                "--features",
                self.features,
                "--target",
                TARGET,
                "--example",
                "focus-replay",
            ],
            &env.pairs(),
        )?;
        fs::write(&self.vectors, section(&self.elf, ".vector_table")?)?;
        Ok(())
    }

    fn guest(&self, extra: &[&str], seconds: u64) -> Guest<'_> {
        Guest {
            machine: "mps2-an386",
            kernel: &self.elf,
            loads: vec![Load::File(&self.vectors, 0)],
            extra: extra.iter().map(|s| s.to_string()).collect(),
            timeout: Duration::from_secs(seconds),
            semihosting: true,
        }
    }

    fn analyser(&self, args: &[&str]) -> Result<Command> {
        cargo(
            self.root,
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
        let mut command = Command::new(self.root.join("target/release/examples/focus-trace"));
        command.args(args);
        Ok(command)
    }

    fn trace_stack(&self) -> Result<()> {
        let floor = format!("{:x}", symbol(&self.elf, "_stack_end")?);
        let mut analyser = self.analyser(&["--settings-stack", &floor])?;
        eprint!(
            "{}",
            self.guest(
                &[
                    "-accel",
                    "tcg,one-insn-per-tb=on",
                    "-D",
                    "/dev/stdout",
                    "-d",
                    "cpu,exec,nochain",
                ],
                360,
            )
            .run_into(Some(&mut analyser))?
        );
        Ok(())
    }
}

fn lines<'a>(log: &'a str, prefix: &str) -> Vec<&'a str> {
    log.lines().filter(|l| l.starts_with(prefix)).collect()
}

pub fn run(root: &Path, o: &Options) -> Result<()> {
    let out = out_dir(root, "rearm/journal")?;
    let journal = Journal {
        root,
        elf: root
            .join("target")
            .join(TARGET)
            .join("release/examples/focus-replay"),
        vectors: out.join("vectors"),
        out,
        features: if o.n2 {
            "settings-replay,n2-reboot"
        } else {
            "settings-replay"
        },
    };
    let mut env = Env(Vec::new());
    for key in [
        "DEFY_SETTINGS_MEMORY",
        "DEFY_SETTINGS_JOURNAL",
        "DEFY_SETTINGS_USB",
    ] {
        env.set(key, "1");
    }
    if o.volume {
        env.set("DEFY_SETTINGS_VOLUME", "1");
        let mut mode = "--settings-volume";
        let mut trace = o.trace;
        if o.stagger {
            if o.compare {
                return Err("Choose either --stagger or --compare".into());
            }
            env.set("DEFY_VOLUME_STAGGER", "1");
            mode = "--stagger-volume";
            trace = true;
        }
        if trace {
            env.set("DEFY_VOLUME_TRACE", "1");
        }
        if o.compare {
            env.set("DEFY_VOLUME_TRACE", "1");
            for bytes in [true, false] {
                if bytes {
                    env.set("DEFY_VOLUME_BYTES", "1");
                } else {
                    env.unset("DEFY_VOLUME_BYTES");
                }
                journal.build(&env)?;
                let trace_file = journal.out.join(format!("compare-{bytes}.trace"));
                let file = fs::File::create(&trace_file)?;
                let mut cat = Command::new("cat");
                cat.stdout(file);
                eprint!(
                    "{}",
                    journal
                        .guest(
                            &[
                                "-accel",
                                "tcg,one-insn-per-tb=on",
                                "-D",
                                "/dev/stdout",
                                "-d",
                                "exec,nochain",
                            ],
                            240,
                        )
                        .run_into(Some(&mut cat))?
                );
            }
            let mut analyser = journal.analyser(&["--compare-volume"])?;
            let mut input = Vec::new();
            for bytes in [true, false] {
                input.extend(fs::read(
                    journal.out.join(format!("compare-{bytes}.trace")),
                )?);
            }
            let concatenated = journal.out.join("compare.trace");
            fs::write(&concatenated, input)?;
            let status = analyser.stdin(fs::File::open(&concatenated)?).status()?;
            if !status.success() {
                return Err("volume comparison failed".into());
            }
            return Ok(());
        }
        journal.build(&env)?;
        let log = journal.guest(&[], 15).run()?;
        fs::write(journal.out.join("volume.log"), &log)?;
        print!("{log}");
        if trace {
            if !log.lines().any(|l| {
                l.starts_with("matched volume timing ")
                    || l.starts_with("matched staggered volume timing ")
            }) {
                return Err("missing volume timing line".into());
            }
            let mut analyser = journal.analyser(&[mode])?;
            eprint!(
                "{}",
                journal
                    .guest(
                        &[
                            "-accel",
                            "tcg,one-insn-per-tb=on",
                            "-D",
                            "/dev/stdout",
                            "-d",
                            "exec,nochain",
                        ],
                        240,
                    )
                    .run_into(Some(&mut analyser))?
            );
        } else {
            check(
                &log,
                &[
                    Expect::Line("first save and pinned cold read passed"),
                    Expect::Line("volume cold read complete"),
                ],
            )?;
        }
        if o.stack {
            journal.trace_stack()?;
        }
        return Ok(());
    }
    if o.parts {
        env.set("DEFY_SETTINGS_PARTS", "1");
        journal.build(&env)?;
        return journal.trace_stack();
    }
    let (trace_mode, runs) = if o.split {
        env.set("DEFY_SETTINGS_SPLIT", "1");
        ("--settings-split", 3)
    } else {
        ("--settings-wired", 1)
    };
    let later = o.later || o.mode || o.cuts.is_some();
    if o.mode {
        env.set("DEFY_SETTINGS_MODE", "1");
    }
    let mut trace_args = vec![trace_mode];
    if later {
        env.set("DEFY_SETTINGS_LATER", "1");
        trace_args.push("--later");
    }
    env.set("DEFY_SETTINGS_AUDIT", "1");
    let mut keys = Vec::new();
    let mut replies = Vec::new();
    for open in [true, false] {
        if open {
            env.set("DEFY_SETTINGS_UNBLOCKED", "1");
        } else {
            env.unset("DEFY_SETTINGS_UNBLOCKED");
        }
        journal.build(&env)?;
        let log = journal.guest(&[], 10).run()?;
        let name = if open { "open" } else { "blocked" };
        fs::write(journal.out.join(format!("{name}.log")), &log)?;
        if log.lines().any(|l| l.starts_with("failed")) {
            return Err(format!("{log}\nreplay failed").into());
        }
        let k = lines(&log, "keyboard ");
        if k.len() != runs * 452 {
            return Err(format!("expected {} keyboard lines, got {}", runs * 452, k.len()).into());
        }
        if runs == 3 && (k[..452] != k[452..904] || k[..452] != k[904..]) {
            return Err("split runs differ".into());
        }
        let drains = lines(&log, "drain=");
        if drains.iter().filter(|l| l.ends_with(" held=false")).count() != runs {
            return Err("unexpected drain lines".into());
        }
        for line in &drains {
            println!("{line}");
        }
        if later {
            let accepted = lines(&log, "later edit accepted");
            if accepted.len() != runs {
                return Err("unexpected later edits".into());
            }
            for line in &accepted {
                println!("{line}");
            }
            replies.push(lines(&log, "queued reply").join("\n"));
        }
        keys.push(k.join("\n"));
    }
    if keys[0] != keys[1] {
        return Err("open and blocked keyboard reports differ".into());
    }
    if later {
        if replies[0] != replies[1] {
            return Err("open and blocked replies differ".into());
        }
        let mut turns: Vec<u32> = replies[1]
            .lines()
            .filter_map(|l| {
                l.strip_prefix("queued reply turn=")?
                    .split(' ')
                    .next()?
                    .parse()
                    .ok()
            })
            .collect();
        turns.sort_unstable();
        turns.dedup();
        let joined = turns
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        env.set("DEFY_SETTINGS_REPLIES", &joined);
    }
    env.unset("DEFY_SETTINGS_AUDIT");
    if let Some(cuts) = &o.cuts {
        env.set("DEFY_SETTINGS_CUTS", "1");
        let expected = match cuts.as_str() {
            "1" => 1704,
            "edit" => {
                env.set("DEFY_SETTINGS_EDIT", "1");
                1752
            }
            "repeat" => {
                env.set("DEFY_SETTINGS_REPEAT", "1");
                2604
            }
            _ => return Err("--cuts takes 1, edit or repeat".into()),
        };
        journal.build(&env)?;
        let log = journal.guest(&[], 120).run()?;
        fs::write(journal.out.join("cuts.log"), &log)?;
        let line = format!("wired recovered {expected} interrupted saves");
        check(&log, &[Expect::Line(&line)])?;
        println!("{line}");
        for key in [
            "DEFY_SETTINGS_CUTS",
            "DEFY_SETTINGS_REPEAT",
            "DEFY_SETTINGS_EDIT",
        ] {
            env.unset(key);
        }
    }
    if o.trace || o.trace_stack {
        journal.build(&env)?;
        if o.trace {
            let mut analyser = journal.analyser(&trace_args)?;
            eprint!(
                "{}",
                journal
                    .guest(
                        &[
                            "-accel",
                            "tcg,one-insn-per-tb=on",
                            "-D",
                            "/dev/stdout",
                            "-d",
                            "exec,nochain",
                        ],
                        200,
                    )
                    .run_into(Some(&mut analyser))?
            );
        }
        if o.trace_stack {
            journal.trace_stack()?;
        }
    }
    Ok(())
}
