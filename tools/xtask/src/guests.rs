//! Clippy for the QEMU guests, which only build for the Thumb target.

use crate::{
    Result,
    harness::{TARGET, cargo},
};
use std::{ffi::OsStr, path::Path};

pub fn check(root: &Path) -> Result<()> {
    let lint = |package: &str, features: &str, env: &[(&str, &OsStr)]| {
        let mut args = vec![
            "clippy",
            "--profile",
            "guest",
            "--target",
            TARGET,
            "-p",
            package,
        ];
        if package == "replay-guests" {
            args.push("--examples");
        }
        if !features.is_empty() {
            args.extend(["--features", features]);
        }
        args.extend(["--", "-D", "warnings"]);
        cargo(root, &args, env)
    };
    for features in ["", "irq-replay", "bazecor-template", "historical"] {
        lint("connection-guest", features, &[])?;
    }
    for features in ["settings-replay", "rf-replay,settings-replay"] {
        lint("replay-guests", features, &[])?;
    }
    let shared = root.join("target/scratch/trial");
    let job = root.join("target/xtask/jobs/trial-historical/scratch/trial");
    let trial = if !shared.join("symbols.rs").is_file() && job.join("symbols.rs").is_file() {
        job
    } else {
        shared
    };
    let symbols = trial.join("symbols.rs");
    let bounded = trial.join("bounded.rs");
    if !symbols.is_file() {
        return Err(
            "run `cargo xtask trial --historical` first so the trial guest has its inputs".into(),
        );
    }
    let env: [(&str, &OsStr); 2] = [
        ("TRIAL_DIR", trial.as_os_str()),
        ("TRIAL_SYMBOLS", symbols.as_os_str()),
    ];
    for features in ["", "historical"] {
        lint("trial-guest", features, &env)?;
    }
    if bounded.is_file() {
        let env: [(&str, &OsStr); 2] = [
            ("TRIAL_DIR", trial.as_os_str()),
            ("TRIAL_SYMBOLS", bounded.as_os_str()),
        ];
        for features in ["historical,bounded", "historical,bounded,rc-replay"] {
            lint("trial-guest", features, &env)?;
        }
    }
    println!("QEMU guests passed Clippy.");
    Ok(())
}
