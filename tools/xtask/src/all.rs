//! Runs the QEMU suites as parallel jobs. Each job gets its own Thumb target, scratch and output
//! directories, so concurrent suites never share a build artefact. Guest timeouts scale with load.

use crate::Result;
use std::{
    collections::VecDeque,
    fs::{self, File},
    path::Path,
    process::Command,
    sync::{Mutex, mpsc},
    thread,
    time::Instant,
};

struct Suite {
    name: &'static str,
    args: &'static [&'static str],
    /// Seconds from the last sequential run, used to start the longest suites first.
    weight: u32,
    backup: bool,
    /// A failure that predates the refactor, recognised by this text in the log.
    known: Option<&'static str>,
}

const fn suite(name: &'static str, args: &'static [&'static str], weight: u32) -> Suite {
    Suite {
        name,
        args,
        weight,
        backup: false,
        known: None,
    }
}

const fn with_backup(mut s: Suite) -> Suite {
    s.backup = true;
    s
}

const SUITES: &[Suite] = &[
    suite("connection", &["connection"], 4),
    suite("samples", &["connection", "--samples"], 1),
    suite(
        "replay-trace",
        &["connection", "--replay", "plain", "--trace-stack"],
        9,
    ),
    suite("rearm", &["rearm"], 49),
    suite("rearm-registration", &["rearm", "--registration"], 29),
    suite(
        "rearm-registration-spi",
        &["rearm", "--registration", "--spi-diagnostics"],
        41,
    ),
    with_backup(suite("trial", &["trial"], 14)),
    with_backup(suite("trial-historical", &["trial", "--historical"], 30)),
    with_backup(suite(
        "trial-candidate",
        &["trial", "--historical", "--candidate"],
        48,
    )),
    suite("rc", &["rc"], 32),
    suite("alarm", &["alarm"], 6),
    suite("alarm-first-save", &["alarm", "--first-save"], 6),
    suite("alarm-legacy", &["alarm", "--entry", "legacy"], 4),
    suite("alarm-key", &["alarm", "--entry", "key"], 6),
];

pub const USAGE: &str = "cargo xtask all [--jobs <n>] [--only <name>[,<name>...]] [--list]";

enum Outcome {
    Passed,
    Known,
    Failed,
    Skipped,
}

pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let cores = thread::available_parallelism().map_or(4, |n| n.get());
    let mut jobs = (cores / 2).max(1);
    let mut only: Option<Vec<&str>> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match *arg {
            "--jobs" => {
                jobs = iter
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|&n| n > 0)
                    .ok_or(USAGE)?;
            }
            "--only" => only = Some(iter.next().ok_or(USAGE)?.split(',').collect()),
            "--list" => {
                for s in SUITES {
                    println!("{}\tcargo xtask {}", s.name, s.args.join(" "));
                }
                return Ok(());
            }
            _ => return Err(USAGE.into()),
        }
    }
    if let Some(names) = &only {
        for name in names {
            if !SUITES.iter().any(|s| s.name == *name) {
                return Err(format!("unknown suite {name}; see --list").into());
            }
        }
    }
    let mut queue: Vec<&'static Suite> = SUITES
        .iter()
        .filter(|s| only.as_ref().is_none_or(|n| n.contains(&s.name)))
        .collect();
    queue.sort_by_key(|s| std::cmp::Reverse(s.weight));
    let total = queue.len();
    let jobs = jobs.min(total.max(1));
    let logs = root.join("target/xtask/jobs");
    fs::create_dir_all(&logs)?;
    let exe = std::env::current_exe()?;
    let backup = std::env::var_os("DYGMA_BACKUP").is_some();
    let scale = std::env::var("XTASK_TIMEOUT_SCALE").unwrap_or_else(|_| "4".into());
    println!(
        "Running {total} suites with {jobs} jobs on {cores} cores. Logs in target/xtask/jobs."
    );
    let start = Instant::now();
    let queue = Mutex::new(VecDeque::from(queue));
    let (tx, rx) = mpsc::channel();
    thread::scope(|scope| {
        for _ in 0..jobs {
            let tx = tx.clone();
            let (queue, logs, exe, scale) = (&queue, &logs, &exe, &scale);
            scope.spawn(move || {
                loop {
                    let Some(suite) = queue.lock().unwrap().pop_front() else {
                        break;
                    };
                    let log = logs.join(format!("{}.log", suite.name));
                    let begun = Instant::now();
                    let outcome = if suite.backup && !backup {
                        Outcome::Skipped
                    } else {
                        execute(root, exe, suite, &log, scale)
                    };
                    let _ = tx.send((suite, outcome, begun.elapsed()));
                }
            });
        }
        drop(tx);
    });
    let mut status = String::new();
    let mut failed = Vec::new();
    for (done, (suite, outcome, elapsed)) in rx.iter().enumerate() {
        let label = match outcome {
            Outcome::Passed => "pass",
            Outcome::Known => "known",
            Outcome::Failed => {
                failed.push(suite.name);
                "FAIL"
            }
            Outcome::Skipped => "skip",
        };
        let secs = elapsed.as_secs();
        println!(
            "[{:>2}/{total}] {label:5} {:24} {secs:>4}s",
            done + 1,
            suite.name
        );
        status.push_str(&format!(
            "{}\t{label}\t{secs}s\tcargo xtask {}\n",
            suite.name,
            suite.args.join(" ")
        ));
    }
    fs::write(logs.join("status.tsv"), status)?;
    println!("Finished in {}s.", start.elapsed().as_secs());
    if !backup {
        println!("Set DYGMA_BACKUP to run the trial suites.");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} suites failed: {}. See target/xtask/jobs/<name>.log.",
            failed.len(),
            failed.join(", ")
        )
        .into())
    }
}

fn execute(root: &Path, exe: &Path, suite: &Suite, log: &Path, scale: &str) -> Outcome {
    let Ok(file) = File::create(log) else {
        return Outcome::Failed;
    };
    let Ok(err) = file.try_clone() else {
        return Outcome::Failed;
    };
    let status = Command::new(exe)
        .current_dir(root)
        .args(suite.args)
        .env("XTASK_JOB", suite.name)
        .env("XTASK_TIMEOUT_SCALE", scale)
        .stdout(file)
        .stderr(err)
        .status();
    match status {
        Ok(s) if s.success() => Outcome::Passed,
        _ => {
            let text = fs::read_to_string(log).unwrap_or_default();
            match suite.known {
                Some(marker) if text.contains(marker) => Outcome::Known,
                _ => Outcome::Failed,
            }
        }
    }
}
