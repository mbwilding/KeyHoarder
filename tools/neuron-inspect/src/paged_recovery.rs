use super::{USAGE, half_port, live};
use defy_half_loader::{
    Image,
    paged::{
        Approval, PAGE_SIZE,
        client::{catalogue_matches, check_source, matches_source, preview_from_stock, transfer},
        product,
    },
    rescue::{Mode, Side},
};
use neuron_inspect::{Result, sha256_hex};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, time::Duration};

const STOCK: &str = "796d136dc419791bd83b4aa54e11ad1101192f52362924cd5fd2434bd0ee731e";
const PREFIX: &str = "09537ec381a1614d4633f844789f338bac80a0752fabeb3a7ba461d45ccdd803";
const WIRED: &str = "d1a809f05793115d05f4e3dc096f63564ddd6b65dac72efa1452bf2c3de3f1da";
const BATTERY: &str = "fbb77fd7bea7a5a9599002f52ef4e781db6f1c7d56d16670cc1eccad4d144960";
const MIXED: &str = "d20d0665c16385668fda25c6de1f82ff4b740fbfa737c929040f3490876a97ff";
const DOCK: &str = "64b398025513be38cccdf5d54bfebb107afa453b0f144addc8adf550bb12d42d";

fn checked(bytes: Vec<u8>, expected: &str) -> Result<Vec<u8>> {
    if sha256_hex(&bytes) != expected {
        return Err(format!("Unexpected scanner image. Expected SHA256 {expected}").into());
    }
    Ok(bytes)
}

fn digest(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

struct Session {
    catalogue: Vec<Approval>,
    selected: usize,
    target: Vec<u8>,
}

impl Session {
    fn load(dir: &Path, name: &str) -> Result<Self> {
        let read = |file: &str, expected| checked(fs::read(dir.join(file))?, expected);
        let stock = read("scanner.stock", STOCK)?;
        let prefix = read("scanner.wired", PREFIX)?;
        let mut wired = stock.clone();
        wired[..prefix.len()].copy_from_slice(&prefix);
        let wired = checked(wired, WIRED)?;
        let (radio, file, pin) = match (
            dir.join("scanner.mixed-budget").try_exists()?,
            dir.join("scanner.dock").try_exists()?,
        ) {
            (true, false) => ("mixed", "scanner.mixed-budget", MIXED),
            (false, true) => ("dock", "scanner.dock", DOCK),
            _ => return Err("Expected exactly one radio scanner package".into()),
        };
        let mut catalogue = Vec::new();
        let mut targets = Vec::new();
        for package in [read("scanner.shared-spi", BATTERY)?, read(file, pin)?] {
            let mut target = stock.clone();
            target[..package.len().next_multiple_of(PAGE_SIZE)].fill(0xff);
            target[..package.len()].copy_from_slice(&package);
            let image =
                Image::parse(&package).map_err(|e| format!("Invalid scanner seal {e:?}"))?;
            let install =
                Approval::install(&image, digest(&wired), digest(&target), digest(&package))
                    .map_err(|e| format!("Invalid scanner install {e:?}"))?;
            let restore = install
                .restore(&stock, digest(&stock))
                .map_err(|e| format!("Invalid stock return {e:?}"))?;
            catalogue.extend([install, restore]);
            targets.push(target);
        }
        for i in [0, 2] {
            catalogue.push(
                catalogue[i]
                    .wired(&wired)
                    .map_err(|e| format!("Invalid wired return {e:?}"))?,
            );
        }
        let hashes = fs::read(dir.join("catalogue.sha256"))?;
        if radio == "dock" {
            catalogue[2] = preview_from_stock(&catalogue[2], &catalogue[3], &stock, &targets[1])
                .map_err(|e| format!("Invalid stock source {e:?}"))?;
        }
        if !catalogue_matches(&catalogue, &hashes) {
            return Err("Scanner plans differ from the Neuron catalogue".into());
        }
        let (selected, target) = match name {
            "battery" => (0, targets.swap_remove(0)),
            choice if choice == radio => (2, targets.swap_remove(1)),
            "wired" => (5, wired),
            "stock" => (3, stock),
            _ => return Err(USAGE.into()),
        };
        Ok(Self {
            catalogue,
            selected,
            target,
        })
    }
}

fn write_requested(side: Side, name: &str, rest: &[&str], hash: &str) -> Result<bool> {
    let requested = live(side, Mode::Stock, rest, hash)?;
    let allowed = matches!((side, name), (_, "wired" | "stock") | (Side::Right, "dock"));
    if requested && !allowed {
        return Err(format!("{side:?} {name} scanner is preview only.").into());
    }
    Ok(requested)
}

pub fn run(flag: &str, dir: &str, args: &[&str]) -> Result<()> {
    let side = match flag {
        "--paged-left" => Side::Left,
        "--paged-right" => Side::Right,
        _ => return Err(USAGE.into()),
    };
    let [name, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let session = Session::load(Path::new(dir), name)?;
    let approval = &session.catalogue[session.selected];
    let hash = sha256_hex(&session.target);
    println!(
        "{side:?} {name} scanner, up to {} pages. Full image SHA256 {hash}",
        approval.span() / PAGE_SIZE
    );
    if matches!(*name, "wired" | "stock") && rest == ["--check"] {
        let source = session
            .catalogue
            .iter()
            .find(|entry| matches_source(entry, &session.target))
            .ok_or_else(|| format!("This catalogue cannot compare a {name} scanner"))?;
        let waiting = std::time::Instant::now();
        let mut port = half_port::wait(product(side), Duration::from_secs(15))?;
        let start = std::time::Instant::now();
        println!(
            "{side:?} scanner port opened after {:.3?}. Requesting read only comparison.",
            waiting.elapsed()
        );
        check_source(&mut port, side, source, &session.target).map_err(|error| {
            std::format!(
                "{side:?} comparison failed after {:.3?}: {error}",
                start.elapsed()
            )
        })?;
        println!(
            "All {} {name} scanner bytes match after {:.3?}. No erase requested.",
            session.target.len(),
            start.elapsed()
        );
        return Ok(());
    }
    if !write_requested(side, name, rest, &hash)? {
        if *name == "dock" {
            println!(
                "Direct from stock, {} pages. Writes are limited to the right half.",
                approval.span() / PAGE_SIZE
            );
        }
        println!("Offline preview. No USB access.");
        return Ok(());
    }
    let mut port = half_port::wait(product(side), Duration::from_secs(15))?;
    let span = transfer(
        &mut port,
        side,
        &session.catalogue,
        approval.request(side),
        &session.target,
    )?;
    println!(
        "Verified all {} bytes after writing {} pages.",
        session.target.len(),
        span / PAGE_SIZE
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recovery_images_and_the_right_dock_scanner_accept_writes() {
        for (side, flag) in [(Side::Left, "--write-left"), (Side::Right, "--write-right")] {
            for name in ["battery", "mixed", "dock", "wired", "stock"] {
                assert!(!write_requested(side, name, &[], WIRED).unwrap());
                assert!(write_requested(side, name, &[flag, STOCK], WIRED).is_err());
                let write = write_requested(side, name, &[flag, WIRED], WIRED);
                if matches!(name, "wired" | "stock") || (side, name) == (Side::Right, "dock") {
                    assert!(write.unwrap());
                } else {
                    assert!(write.unwrap_err().to_string().contains("preview only"));
                }
            }
        }
    }

    #[test]
    fn damaged_package_rejected() {
        let bytes = vec![1, 2, 3];
        let hash = sha256_hex(&bytes);
        assert!(checked(bytes, &hash).is_ok());
        assert!(checked(vec![1, 2, 4], &hash).is_err());
    }
}
