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
    /// Estimated runtime in seconds. Longer suites start first.
    weight: u32,
    inputs: Inputs,
}

#[derive(Clone, Copy)]
enum Inputs {
    BuiltIn,
    Firmware,
}

const fn suite(
    name: &'static str,
    args: &'static [&'static str],
    weight: u32,
    inputs: Inputs,
) -> Suite {
    Suite {
        name,
        args,
        weight,
        inputs,
    }
}

use Inputs::{BuiltIn, Firmware};

const SUITES: &[Suite] = &[
    suite("connection", &["connection"], 4, Firmware),
    suite("samples", &["connection", "--samples"], 1, BuiltIn),
    suite(
        "replay-trace",
        &["connection", "--replay", "plain", "--trace-stack"],
        9,
        BuiltIn,
    ),
    suite("rearm", &["rearm"], 49, Firmware),
    suite(
        "rearm-registration",
        &["rearm", "--registration"],
        29,
        Firmware,
    ),
    suite(
        "rearm-registration-spi",
        &["rearm", "--registration", "--spi-diagnostics"],
        41,
        Firmware,
    ),
    suite("trial", &["trial"], 14, Firmware),
    suite("trial-historical", &["trial", "--historical"], 30, Firmware),
    suite(
        "trial-candidate",
        &["trial", "--historical", "--candidate"],
        48,
        Firmware,
    ),
    suite("rc", &["rc"], 32, Firmware),
    suite("alarm", &["alarm"], 6, BuiltIn),
    suite("alarm-first-save", &["alarm", "--first-save"], 6, Firmware),
    suite("alarm-legacy", &["alarm", "--entry", "legacy"], 4, Firmware),
    suite("alarm-key", &["alarm", "--entry", "key"], 6, Firmware),
];

pub const USAGE: &str = "cargo xtask all [--jobs <n>] [--only <name>[,<name>...]] [--list]";

enum Outcome {
    Passed,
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
    let firmware = std::env::var_os("DEFY_TEST_DATA").is_some();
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
                    let outcome = if !firmware && matches!(suite.inputs, Inputs::Firmware) {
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
            Outcome::Failed => {
                failed.push(suite.name);
                "FAIL"
            }
            Outcome::Skipped => "skip",
        };
        let reason = match outcome {
            Outcome::Skipped => " (set DEFY_TEST_DATA)",
            _ => "",
        };
        let secs = elapsed.as_secs();
        println!(
            "[{:>2}/{total}] {label:5} {:24} {secs:>4}s{reason}",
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
        _ => Outcome::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_suites_follow_the_supplied_inputs() {
        let independent: Vec<_> = SUITES
            .iter()
            .filter(|s| matches!(s.inputs, Inputs::BuiltIn))
            .map(|s| s.name)
            .collect();
        assert_eq!(independent, ["samples", "replay-trace", "alarm"]);
    }
}
