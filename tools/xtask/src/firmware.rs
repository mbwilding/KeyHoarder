//! Builds the firmware each keyboard manifest declares.

use crate::Result;
use keyboards::{ALL, Firmware, Keyboard};
use std::{fs, path::Path, process::Command};

pub fn list() -> Result<()> {
    for keyboard in ALL {
        println!(
            "{}/{}  {}  {} keys, {} by {}",
            keyboard.vendor,
            keyboard.model,
            keyboard.name,
            keyboard.keys.len(),
            keyboard.rows,
            keyboard.columns
        );
        for firmware in keyboard.firmware {
            println!(
                "  {}  {} for {}",
                firmware.board, firmware.package, firmware.target
            );
        }
    }
    Ok(())
}

fn arguments(firmware: &Firmware) -> Vec<String> {
    let mut arguments: Vec<String> = [
        "build",
        "--locked",
        "--release",
        "--target",
        firmware.target,
        "-p",
        firmware.package,
    ]
    .map(String::from)
    .to_vec();
    if !firmware.features.is_empty() {
        let features: Vec<String> = firmware
            .features
            .iter()
            .map(|feature| format!("{}/{feature}", firmware.package))
            .collect();
        arguments.push("--features".into());
        arguments.push(features.join(","));
    }
    arguments
}

fn selected(filter: Option<&str>) -> Result<Vec<(&'static Keyboard, &'static Firmware)>> {
    let mut parts = filter.unwrap_or("").split('/').filter(|p| !p.is_empty());
    let (vendor, model, board) = (parts.next(), parts.next(), parts.next());
    let matches = |want: Option<&str>, have: &str| want.is_none_or(|w| w == have);
    let builds: Vec<_> = ALL
        .iter()
        .filter(|k| matches(vendor, k.vendor) && matches(model, k.model))
        .flat_map(|k| k.firmware.iter().map(move |f| (k, f)))
        .filter(|(_, f)| matches(board, f.board))
        .collect();
    if builds.is_empty() {
        return Err(format!(
            "no firmware matches {}; see cargo xtask keyboards",
            filter.unwrap_or("any keyboard")
        )
        .into());
    }
    Ok(builds)
}

pub fn build(root: &Path, filter: Option<&str>) -> Result<()> {
    for (keyboard, firmware) in selected(filter)? {
        println!(
            "Building {}/{}/{}",
            keyboard.vendor, keyboard.model, firmware.board
        );
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| root.join("target"), |dir| root.join(dir));
        let release = target.join(firmware.target).join("release");
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .current_dir(root)
            .env(
                "KEYBOARD",
                format!("{}/{}", keyboard.vendor, keyboard.model),
            )
            .args(arguments(firmware));
        let shared = firmware.artifact != firmware.package;
        let build_dir = if shared {
            let dir = target.join("controllers").join(firmware.artifact);
            cargo.arg("--target-dir").arg(&dir);
            dir
        } else {
            target
        };
        if !cargo.status()?.success() {
            return Err(format!("{} failed to build", firmware.package).into());
        }
        let image = release.join(firmware.artifact);
        if shared {
            fs::create_dir_all(&release)?;
            let binary = build_dir
                .join(firmware.target)
                .join("release")
                .join(firmware.package);
            let staged = image.with_extension("tmp");
            fs::copy(binary, &staged)?;
            fs::rename(staged, &image)?;
        }
        println!("Built {}", image.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defy_build_matches_the_cargo_alias() {
        let builds = selected(Some("dygma/defy")).unwrap();
        assert_eq!(builds.len(), 1);
        let alias = "build --locked --release --target thumbv7em-none-eabihf -p dygma-neuron-wireless --features dygma-neuron-wireless/device";
        assert_eq!(arguments(builds[0].1).join(" "), alias);
        assert_eq!(
            selected(Some("dygma/defy/neuron-wireless")).unwrap(),
            builds
        );
        assert_eq!(
            selected(None).unwrap().len(),
            ALL.iter().map(|k| k.firmware.len()).sum::<usize>()
        );
    }

    #[test]
    fn shared_controller_builds_keep_separate_images_and_loaders() {
        let moonlander = selected(Some("zsa/moonlander")).unwrap()[0].1;
        let voyager = selected(Some("zsa/voyager/stm32f303")).unwrap()[0].1;
        assert_eq!(moonlander.package, voyager.package);
        assert_eq!(moonlander.artifact, "zsa-moonlander");
        assert_eq!(voyager.artifact, "zsa-voyager");
        assert!(
            arguments(moonlander)
                .join(" ")
                .contains("stm32f303/rom-dfu")
        );
        assert!(arguments(voyager).join(" ").contains("stm32f303/ignition"));
    }
}
