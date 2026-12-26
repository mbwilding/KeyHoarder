use crate::{
    Result,
    firmware::controller_command,
    harness::{cargo, scratch},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn target(root: &Path) -> PathBuf {
    root.join(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()))
}

pub fn emulator(root: &Path) -> Result<PathBuf> {
    cargo(
        root,
        &[
            "build",
            "-p",
            "defy-tools",
            "--features",
            "emulator",
            "--bin",
            "defy-replay",
        ],
        &[],
    )?;
    Ok(target(root)
        .join("debug")
        .join(format!("defy-replay{}", env::consts::EXE_SUFFIX)))
}

fn check(command: &mut Command) -> Result<()> {
    if !command.status()?.success() {
        return Err(format!("{command:?} failed").into());
    }
    Ok(())
}

fn budgets(root: &Path) -> Result<()> {
    defy_tools::scanner()?;
    for (feature, limit, opt) in [("shared-spi", 24320, "s"), ("rf-budget", 40960, "z")] {
        check(
            controller_command(root)
                .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", opt)
                .env("RUSTFLAGS", "-Zemit-stack-sizes")
                .args([
                    "--offline",
                    "-p",
                    "defy-half",
                    "--features",
                    feature,
                    "--bin",
                    "half-budget",
                    "--target",
                    "thumbv6m-none-eabi",
                ]),
        )?;
        let bytes = fs::read(target(root).join("thumbv6m-none-eabi/release/half-budget"))?;
        defy_tools::scanner::inspect(&bytes)?.budget(limit)?;
    }
    cargo(
        root,
        &[
            "test",
            "--release",
            "-p",
            "dygma-half-loader",
            "--features",
            "host,rescue",
            "--test",
            "recovery",
            "paged::",
            "--",
            "--include-ignored",
            "--nocapture",
        ],
        &[],
    )
}

pub fn test(root: &Path, args: &[&str]) -> Result<()> {
    if args == ["--budget"] {
        return budgets(root);
    }
    let replay = emulator(root)?;
    match args {
        ["--service-loader", archive, images @ ..] if !images.is_empty() => {
            return check(
                Command::new(replay)
                    .args(["service-loader", archive])
                    .args(images),
            );
        }
        ["--cold-cable", work] => return check(Command::new(replay).args(["cold-cable", work])),
        [] => (),
        _ => return Err(
            "expected scanner-test [--budget | --cold-cable DIR | --service-loader ZIP IMAGE...]"
                .into(),
        ),
    }
    for suite in ["rf-boot", "rf-replies"] {
        check(Command::new(&replay).arg(suite))?;
    }
    let work = scratch(root, "scanner-test");
    if work.try_exists()? {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    for feature in ["keys-only", "layout"] {
        check(
            controller_command(root)
                .env("RUSTFLAGS", "-Zemit-stack-sizes")
                .args([
                    "--offline",
                    "-p",
                    "defy-half",
                    "--features",
                    feature,
                    "--bin",
                    "half-layout",
                    "--target",
                    "thumbv6m-none-eabi",
                ]),
        )?;
        fs::copy(
            target(root).join("thumbv6m-none-eabi/release/half-layout"),
            work.join(feature),
        )?;
    }
    cargo(
        root,
        &[
            "build",
            "--release",
            "-p",
            "defy-half",
            "--example",
            "half-peer",
        ],
        &[],
    )?;
    let peer = target(root)
        .join("release/examples")
        .join(format!("half-peer{}", env::consts::EXE_SUFFIX));
    check(
        Command::new(replay)
            .arg("wired")
            .arg(work.join("layout"))
            .arg(work.join("keys-only"))
            .arg(peer)
            .arg(&work),
    )?;
    let test = |name: &str, args: &[&str]| {
        let path = work.join(format!("defy-{name}-lab.bin"));
        cargo(root, args, &[("DEFY_HALF_CANDIDATE", path.as_os_str())])
    };
    test(
        "wired",
        &[
            "test",
            "--release",
            "-p",
            "defy-half",
            "-p",
            "dygma-half-loader",
            "--",
            "--include-ignored",
            "--skip",
            "board::tests::usb::arm::",
            "--nocapture",
        ],
    )?;
    cargo(
        root,
        &[
            "test",
            "-p",
            "dygma-neuron-wireless",
            "--test",
            "usb",
            "rf::scanners::",
        ],
        &[],
    )?;
    for name in ["keys", "strip", "bright"] {
        test(
            name,
            &[
                "test",
                "--release",
                "-p",
                "dygma-half-loader",
                "--test",
                "recovery",
                "rollback_to_stock",
                "--",
                "--ignored",
                "--nocapture",
            ],
        )?;
    }
    println!("Checked scanner images in {}", work.display());
    Ok(())
}
