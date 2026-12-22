//! Builds the firmware each keyboard manifest declares.

use crate::Result;
use keyboards::{ALL, Firmware, Keyboard};
use std::{path::Path, process::Command};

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
        let status = Command::new(env!("CARGO"))
            .current_dir(root)
            .env(
                "KEYBOARD",
                format!("{}/{}", keyboard.vendor, keyboard.model),
            )
            .args(arguments(firmware))
            .status()?;
        if !status.success() {
            return Err(format!("{} failed to build", firmware.package).into());
        }
        println!(
            "Built target/{}/release/{}",
            firmware.target, firmware.package
        );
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
        assert_eq!(selected(Some("zsa")).unwrap().len(), 2);
        assert_eq!(
            selected(Some("zsa/moonlander")).unwrap()[0].1.package,
            "zsa-moonlander"
        );
    }

    #[test]
    fn the_voyager_has_its_own_build() {
        let builds = selected(Some("zsa/voyager")).unwrap();
        assert_eq!(builds, selected(Some("zsa/voyager/stm32f303")).unwrap());
        assert_eq!(
            arguments(builds[0].1).join(" "),
            "build --locked --release --target thumbv7em-none-eabihf -p zsa-voyager --features zsa-voyager/device"
        );
    }
}
