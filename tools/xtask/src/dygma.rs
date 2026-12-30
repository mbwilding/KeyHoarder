use crate::Result;
use std::{fs, path::Path, process::Command};

pub mod alarm;
pub mod connection;
pub mod guests;
pub mod rearm;
pub mod scanner;
pub mod trial;

pub const KEYBOARD: &str = "dygma/defy-wireless";

fn cargo(root: &Path, args: &[&str], env: &[(&str, &std::ffi::OsStr)]) -> Result<()> {
    crate::harness::cargo(root, KEYBOARD, args, env)
}

pub fn controller_command(root: &Path) -> Command {
    let mut cmd = crate::firmware::controller_command(root);
    cmd.env("KEYBOARD", KEYBOARD);
    cmd
}

pub fn companion(
    root: &Path,
    target: &Path,
    id: &str,
    build: keyboards::Build,
    run: Option<u64>,
) -> Result<Vec<u8>> {
    let keyboards::Build::Companion {
        package,
        binary,
        features,
        mcu,
    } = build
    else {
        return Err("Expected a companion build".into());
    };
    let status = controller_command(root)
        .arg("--target-dir")
        .arg(target)
        .envs(run.map(|n| ("GITHUB_RUN_NUMBER", n.to_string())))
        .env("KEYBOARD", id)
        .env("RUSTFLAGS", "-Zemit-stack-sizes")
        .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "z")
        .args([
            "-p",
            package,
            "--features",
            features,
            "--bin",
            binary,
            "--target",
            mcu.target(),
        ])
        .status()?;
    if !status.success() {
        return Err("Scanner build failed".into());
    }
    let elf = target.join(mcu.target()).join("release").join(binary);
    let image = defy_tools::scanner::inspect(&fs::read(&elf)?)?.build(255, 255)?;
    dygma_half_loader::Image::parse(&image).map_err(|e| format!("Invalid scanner image: {e:?}"))?;
    fs::write(elf.with_extension("bin"), &image)?;
    Ok(image)
}
