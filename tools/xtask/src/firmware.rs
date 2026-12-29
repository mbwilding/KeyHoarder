//! Builds the firmware each keyboard manifest declares.

use crate::Result;
use keyboards::{ALL, Firmware, Keyboard};
use std::{fs, path::Path, process::Command};

pub fn list() -> Result<()> {
    for keyboard in ALL {
        println!(
            "{}/{}  {}  {} keys, {} by {}",
            keyboard.vendor,
            keyboard.directory,
            keyboard.display_name,
            keyboard.keys.len(),
            keyboard.rows,
            keyboard.columns
        );
        for firmware in keyboard.firmware {
            println!(
                "  {}  {} for {}",
                firmware.board,
                firmware.package(),
                firmware.target()
            );
        }
    }
    Ok(())
}

pub fn controller_command(root: &Path) -> Command {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.current_dir(root).env("RUSTC_BOOTSTRAP", "1").args([
        "build",
        "--locked",
        "--release",
        "-Zbuild-std=core",
    ]);
    cargo
}

fn arguments(firmware: &Firmware) -> Vec<String> {
    let mut arguments: Vec<String> = ["--target", firmware.target(), "-p", firmware.package()]
        .map(String::from)
        .to_vec();
    if !firmware.features().is_empty() {
        let features: Vec<String> = firmware
            .features()
            .iter()
            .map(|feature| format!("{}/{feature}", firmware.package()))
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
        .filter(|k| matches(vendor, k.vendor) && matches(model, k.directory))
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

pub fn build(root: &Path, filter: Option<&str>, extra: &[&str]) -> Result<()> {
    build_version(root, filter, extra, None)?;
    let target = root.join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
    for (keyboard, firmware) in selected(filter)? {
        if let Some(install) = firmware.first_install
            && install.driver == keyboards::InstallDriver::FocusUf2
        {
            let name = install.scanner_artifact.ok_or("Missing scanner profile")?;
            let scanner = build_scanner(
                root,
                &target.join("controllers").join(firmware.artifact),
                &format!("{}/{}", keyboard.vendor, keyboard.directory),
                firmware.controller,
                None,
            )?;
            let halves = target
                .join(firmware.target())
                .join("release")
                .join(firmware_manifest::filename(name));
            fs::write(&halves, scanner)?;
            println!("Built {}", halves.display());
        }
    }
    Ok(())
}

fn build_version(
    root: &Path,
    filter: Option<&str>,
    extra: &[&str],
    run: Option<u64>,
) -> Result<()> {
    for (keyboard, firmware) in selected(filter)? {
        println!(
            "Building {}/{}/{}",
            keyboard.vendor, keyboard.directory, firmware.board
        );
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| root.join("target"), |dir| root.join(dir));
        let release = target.join(firmware.target()).join("release");
        let mut cargo = controller_command(root);
        cargo.envs(run.map(|n| ("GITHUB_RUN_NUMBER", n.to_string())));
        cargo
            .env(
                "KEYBOARD",
                format!("{}/{}", keyboard.vendor, keyboard.directory),
            )
            .args(arguments(firmware))
            .args(extra);
        if firmware.controller.check_stack() {
            cargo.env("RUSTFLAGS", "-Zemit-stack-sizes");
        }
        let nice_nano = firmware.nice_nano();
        let shared = firmware.artifact != firmware.package();
        let build_dir = if shared {
            let dir = target.join("controllers").join(firmware.artifact);
            cargo.arg("--target-dir").arg(&dir);
            dir
        } else {
            target
        };
        if !cargo.status()?.success() {
            return Err(format!("{} failed to build", firmware.package()).into());
        }
        let image = release.join(firmware.artifact);
        if shared {
            fs::create_dir_all(&release)?;
            let binary = build_dir
                .join(firmware.target())
                .join("release")
                .join(firmware.package());
            if firmware.controller.check_stack() {
                check_stack(&binary)?;
            }
            let staged = image.with_extension("tmp");
            fs::copy(binary, &staged)?;
            fs::rename(staged, &image)?;
        }
        println!("Built {}", image.display());
        if firmware.controller.loader() == keyboards::Loader::FocusUf2 || nice_nano {
            let uf2 = image.with_extension("uf2");
            let bytes = crate::image::flash_image(&fs::read(&image)?)?;
            let encoded = if nice_nano {
                firmware_installer::uf2::nice_nano(&bytes, firmware.artifact)?
            } else {
                firmware_installer::dygma::uf2::rp2040(&bytes)?
            };
            fs::write(&uf2, encoded)?;
            println!("Built {}", uf2.display());
        }
    }
    Ok(())
}

fn check_stack(binary: &Path) -> Result<()> {
    use object::{Object, ObjectSection, ObjectSymbol};
    let bytes = fs::read(binary)?;
    let elf = object::File::parse(bytes.as_slice())?;
    let address = |name: &str| {
        elf.symbol_by_name(name)
            .map(|s| s.address())
            .ok_or("missing stack boundary")
    };
    let available = address("_stack_start")?
        .checked_sub(address("__euninit")?)
        .ok_or("invalid RAM layout")?;
    let data = elf
        .section_by_name(".stack_sizes")
        .ok_or("missing stack sizes")?
        .data()?;
    let mut largest = [0u64; 2];
    for size in firmware_tools::stack_sizes(data)? {
        let size = u64::from(size);
        if size > largest[0] {
            largest[0] = size;
            largest.sort_unstable();
        }
    }
    check_frames(largest, available)
}

fn check_frames([second, first]: [u64; 2], available: u64) -> Result<()> {
    // Screen for large temporaries. This is not a full call graph bound.
    println!("Largest frames {first} and {second} bytes, {available} bytes available");
    if second == 0 || first + second + 1024 > available {
        return Err("missing stack records or insufficient controller stack space".into());
    }
    Ok(())
}

pub fn web(root: &Path, previous: Option<&Path>) -> Result<()> {
    use crate::{image::application_image, trial::web_controller};
    use firmware_manifest::Manifest;
    let target = root.join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
    let out = target.join("web-firmware");
    fs::create_dir_all(&out)?;
    let mut release = Manifest::current();
    let previous = previous
        .map(fs::read)
        .transpose()?
        .map(|json| Manifest::parse(&json))
        .transpose()?;
    let mut publish =
        |artifact: &str, build: &mut dyn FnMut(Option<u64>) -> Result<Vec<u8>>| -> Result<()> {
            let bytes = release.build_image(artifact, previous.as_ref(), build)?;
            let image = release.image(artifact)?;
            println!("{}  {}  {}", image.version, image.sha256, image.name);
            fs::write(out.join(&image.name), bytes)?;
            Ok(())
        };
    for (keyboard, firmware) in selected(None)? {
        let id = format!("{}/{}", keyboard.vendor, keyboard.directory);
        let artifact = firmware.artifact;
        if firmware.nice_nano() {
            publish(artifact, &mut |run| {
                build_version(root, Some(&format!("{id}/{}", firmware.board)), &[], run)?;
                let bytes = fs::read(
                    target
                        .join(firmware.target())
                        .join("release")
                        .join(firmware_manifest::filename(artifact)),
                )?;
                let image = firmware_installer::uf2::Image::check(bytes, artifact)
                    .ok_or("Invalid nice!nano release image")?;
                Ok(image.bytes().to_vec())
            })?;
            continue;
        }
        let Some(install) = firmware.first_install else {
            continue;
        };
        match install.driver {
            keyboards::InstallDriver::Stm32Dfu => {
                publish(artifact, &mut |run| {
                    build_version(root, Some(&format!("{id}/{}", firmware.board)), &[], run)?;
                    application_image(&fs::read(
                        target
                            .join(firmware.target())
                            .join("release")
                            .join(artifact),
                    )?)
                })?;
            }
            keyboards::InstallDriver::FocusUf2 => {
                let dir = target.join("controllers").join(artifact);
                let scanner = install.scanner_artifact.ok_or("Missing scanner profile")?;
                publish(scanner, &mut |run| {
                    build_scanner(root, &dir, &id, firmware.controller, run)
                })?;
                publish(artifact, &mut |run| {
                    build_version(root, Some(&format!("{id}/{}", firmware.board)), &[], run)?;
                    Ok(fs::read(
                        target
                            .join(firmware.target())
                            .join("release")
                            .join(firmware_manifest::filename(artifact)),
                    )?)
                })?;
            }
            keyboards::InstallDriver::FocusN2 => {
                if !dygma_device::defy::supports_install(keyboard, firmware) {
                    return Err(format!("Unsupported N2 installation target {id}").into());
                }
                let scanner = install.scanner_artifact.ok_or("Missing scanner profile")?;
                publish(scanner, &mut |run| {
                    build_scanner(root, &target, &id, firmware.controller, run)
                })?;
                publish(artifact, &mut |run| web_controller(root, &id, run))?;
            }
        }
    }
    if let Some(previous) = previous {
        release.desktop = previous.desktop.clone();
        release.check_release(&previous)?;
    }
    println!("Firmware release {}", release.version);
    for (name, contents) in release.metadata() {
        fs::write(out.join(name), contents)?;
    }
    Ok(())
}

fn build_scanner(
    root: &Path,
    target: &Path,
    id: &str,
    controller: keyboards::Controller,
    run: Option<u64>,
) -> Result<Vec<u8>> {
    let status = controller_command(root)
        .arg("--target-dir")
        .arg(target)
        .envs(run.map(|n| ("GITHUB_RUN_NUMBER", n.to_string())))
        .env("KEYBOARD", id)
        .env("RUSTFLAGS", "-Zemit-stack-sizes")
        .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "z")
        .args([
            "-p",
            "defy-half",
            "--features",
            if controller == keyboards::Controller::NeuronWired {
                "layout"
            } else {
                "layout,dock-budget,mixed-budget"
            },
            "--bin",
            "half-layout",
            "--target",
            keyboards::Mcu::Rp2040.target(),
        ])
        .status()?;
    if !status.success() {
        return Err("Scanner build failed".into());
    }
    let elf = target.join("thumbv6m-none-eabi/release/half-layout");
    let image = defy_tools::scanner::inspect(&fs::read(&elf)?)?.build(255, 255)?;
    dygma_half_loader::Image::parse(&image).map_err(|e| format!("Invalid scanner image: {e:?}"))?;
    fs::write(elf.with_extension("bin"), &image)?;
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stm32_rejects_the_oversized_usb_task() {
        assert!(check_frames([1304, 14436], 9256).is_err());
        assert!(check_frames([1712, 4456], 8528).is_ok());
        assert!(check_frames([0, 0], 9256).is_err());
    }

    #[test]
    fn controller_builds_rebuild_core_in_release_mode() {
        let builds = selected(Some("dygma/defy-wireless")).unwrap();
        assert_eq!(builds.len(), 1);
        let mut command = controller_command(Path::new("."));
        command.args(arguments(builds[0].1));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args,
            [
                "build",
                "--locked",
                "--release",
                "-Zbuild-std=core",
                "--target",
                "thumbv7em-none-eabihf",
                "-p",
                "dygma-neuron-wireless",
                "--features",
                "dygma-neuron-wireless/device"
            ]
        );
        assert_eq!(
            selected(Some("dygma/defy-wireless/neuron-wireless")).unwrap(),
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
        let voyager = selected(Some("zsa/voyager-classic/stm32f303")).unwrap()[0].1;
        assert_eq!(moonlander.package(), voyager.package());
        assert_eq!(moonlander.artifact, "zsa-moonlander");
        assert_eq!(voyager.artifact, "zsa-voyager-classic");
        assert!(
            arguments(moonlander)
                .join(" ")
                .contains("stm32f303/rom-dfu")
        );
        assert!(arguments(voyager).join(" ").contains("stm32f303/ignition"));
    }
}
