//! Build scanner approvals and their digest list in the temporary Neuron workspace.

use crate::{
    Result,
    firmware::controller_command,
    harness::{edit, pinned, sha256},
};
use defy_tools::scanner::inspect;
use dygma_half_loader::backup::{CHUNK, SIZE};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const PAGE: usize = 4096;
const DOCK: &str = "dock-budget,mixed-budget";
const STOCK: &str = "796d136dc419791bd83b4aa54e11ad1101192f52362924cd5fd2434bd0ee731e";
const WIRED: &str = "d1a809f05793115d05f4e3dc096f63564ddd6b65dac72efa1452bf2c3de3f1da";
type Hash = [u8; 32];

pub(super) fn wired_reference() -> Result<Vec<u8>> {
    let mut saved = pinned(
        &defy_tools::file("defy-bright-lab.bin")?,
        "30d1996b1e08a466879da9b14e609022a31ea8ac29d4eb3fe5f042a8bff89c66",
    )?;
    if saved.len() > 4 * PAGE {
        return Err("wired reference exceeds four pages".into());
    }
    saved.resize(4 * PAGE, 0xff);
    Ok(saved)
}

pub(super) enum Source<'a> {
    Budget,
    Monitor,
    Dock,
    Rehearsal(&'a Path),
}

fn scratch(work: &Path, parents: &[&str]) -> Result<()> {
    let name = work
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str());
    if work.file_name() != Some("clock-build".as_ref())
        || !name.is_some_and(|n| parents.contains(&n))
        || !work.join("hal/src/trial_clock.rs").is_file()
    {
        return Err(format!("expected scratch build at {}", work.display()).into());
    }
    Ok(())
}

fn build(root: &Path, work: Option<&Path>, feature: &str) -> Result<Vec<u8>> {
    let target = "thumbv6m-none-eabi";
    let mut cargo = controller_command(root);
    cargo
        .env("RUSTFLAGS", "-Zemit-stack-sizes")
        .arg("--offline");
    if matches!(feature, "rf-budget" | "mixed-budget" | DOCK) {
        cargo.env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "z");
    }
    let (dir, features, bin) = if let Some(work) = work {
        let dir = work.join("target");
        cargo
            .arg("--manifest-path")
            .arg(work.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&dir);
        (dir, format!("layout,{feature}"), "half-layout")
    } else {
        let dir =
            root.join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
        (dir, feature.to_owned(), "half-budget")
    };
    let status = cargo
        .args([
            "-p",
            "defy-half",
            "--features",
            &features,
            "--bin",
            bin,
            "--target",
            target,
        ])
        .status()?;
    if !status.success() {
        return Err(format!("scanner build failed for {feature}").into());
    }
    Ok(fs::read(dir.join(target).join("release").join(bin))?)
}

fn candidate(root: &Path, feature: &str, limit: usize) -> Result<Vec<u8>> {
    let elf = build(root, None, feature)?;
    let layout = inspect(&elf)?;
    let mut image = vec![0; layout.budget(limit)?];
    // Measurement images omit the seal and vectors so the loader cannot boot them.
    image[4608..4608 + layout.code.len()].copy_from_slice(layout.code);
    Ok(image)
}

fn monitored(root: &Path, work: &Path, feature: &str) -> Result<Vec<u8>> {
    let parents: &[&str] = if feature == DOCK {
        &[
            "dock-check",
            "dock-recovery-check",
            "dock-config-check",
            "dock-battery-check",
        ]
    } else {
        &["scanner-budget"]
    };
    scratch(work, parents)?;
    let elf = build(root, Some(work), feature)?;
    let image = inspect(&elf)?.build(255, 255)?;
    let pages = match feature {
        DOCK => 13,
        "shared-spi" => 6,
        _ => 10,
    };
    if image.len().div_ceil(PAGE) != pages {
        return Err(format!("unexpected {feature} size of {} bytes", image.len()).into());
    }
    let name = if feature == DOCK { "dock" } else { feature };
    fs::write(work.join(format!("scanner.{name}.elf")), elf)?;
    println!(
        "Sealed {feature} {} bytes, SHA256 {}",
        image.len(),
        sha256(&image)
    );
    Ok(image)
}

pub(super) fn dock(root: &Path, work: &Path) -> Result<()> {
    let work = work.canonicalize()?;
    let image = monitored(root, &work, DOCK)?;
    Ok(fs::write(work.join("scanner.dock"), image)?)
}

fn digest(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

#[derive(Default)]
struct Approvals {
    entries: Vec<String>,
    hashes: Vec<Hash>,
}

impl Approvals {
    fn push(
        &mut self,
        operation: &str,
        package: &[u8],
        before: Hash,
        after: Hash,
        identity: Hash,
        capacity: usize,
    ) -> Result<()> {
        let length = package.len();
        let count = length.div_ceil(PAGE);
        if !(5..=capacity).contains(&count) {
            return Err("unexpected recovery span".into());
        }
        let mut pages: Vec<Hash> = package.chunks(PAGE).map(digest).collect();
        self.hashes.extend_from_slice(&pages);
        pages.resize(capacity, [0; 32]);
        let body: Hash = Sha256::new()
            .chain_update(&package[CHUNK..])
            .chain_update(vec![0xff; count * PAGE - length])
            .finalize()
            .into();
        self.hashes.extend([body, before, after, identity]);
        self.entries.push(format!(
            "Approval {{ plan: Plan {{ pages: {pages:?}, length: {length}, body: {body:?} }}, package: {identity:?}, before: {before:?}, after: {after:?}, operation: Operation::{operation} }}"
        ));
        Ok(())
    }

    fn table(self) -> String {
        format!(
            "\npub static BUDGET: [Approval; {}] = [{}];\n",
            self.entries.len(),
            self.entries.join(",\n")
        )
    }
}

impl Source<'_> {
    fn is_dock(&self) -> Result<bool> {
        match self {
            Self::Rehearsal(dir) => {
                let dock = dir.join("scanner.dock").try_exists()?;
                if dock == dir.join("scanner.mixed-budget").try_exists()? {
                    return Err("expected one radio package".into());
                }
                Ok(dock)
            }
            _ => Ok(matches!(self, Self::Dock)),
        }
    }

    fn package(&self, root: &Path, work: &Path, feature: &str, limit: usize) -> Result<Vec<u8>> {
        match self {
            Self::Rehearsal(dir) => {
                let pin = match feature {
                    "shared-spi" => {
                        "fbb77fd7bea7a5a9599002f52ef4e781db6f1c7d56d16670cc1eccad4d144960"
                    }
                    "dock" => "70e5796d5ba2211b9c0c8c8e749abb7faa2e90ab920dc6abb295c53c7cc1d517",
                    "mixed-budget" => {
                        "d20d0665c16385668fda25c6de1f82ff4b740fbfa737c929040f3490876a97ff"
                    }
                    _ => return Err("unexpected rehearsal package".into()),
                };
                pinned(&dir.join(format!("scanner.{feature}")), pin)
            }
            Self::Dock => {
                let scratch = work.ancestors().nth(2).ok_or("missing scratch parent")?;
                if feature == "dock" {
                    let image =
                        fs::read(scratch.join("dock-recovery-check/clock-build/scanner.dock"))?;
                    if image.len().div_ceil(PAGE) != 13 {
                        return Err("expected thirteen dock pages".into());
                    }
                    Ok(image)
                } else {
                    Ok(fs::read(
                        scratch.join("scanner-budget/clock-build/scanner.shared-spi"),
                    )?)
                }
            }
            Self::Monitor => monitored(root, work, feature),
            Self::Budget => candidate(root, feature, limit),
        }
    }

    fn verify(&self, name: &str, data: &[u8]) -> Result<()> {
        if let Self::Rehearsal(dir) = self
            && fs::read(dir.join(name))? != data
        {
            return Err(format!("{name} differs from rehearsal").into());
        }
        Ok(())
    }

    fn catalogue(&self, root: &Path, work: &Path, dock: bool) -> Result<String> {
        let capacity = if dock { 13 } else { 10 };
        let mut stock = defy_tools::scanner()?;
        stock.extend([0xff; CHUNK]);
        if stock.len() != SIZE || sha256(&stock) != STOCK {
            return Err("unexpected stock scanner".into());
        }
        self.verify("scanner.stock", &stock)?;
        fs::write(work.join("scanner.stock"), &stock)?;
        let stock_digest = digest(&stock);
        let wired: Hash =
            std::array::from_fn(|i| u8::from_str_radix(&WIRED[2 * i..2 * i + 2], 16).unwrap());
        let mut saved = Vec::new();
        if !matches!(self, Self::Budget) {
            saved = wired_reference()?;
            self.verify("scanner.wired", &saved)?;
            if matches!(self, Self::Rehearsal(_)) {
                fs::write(work.join("scanner.wired"), &saved)?;
            }
            saved.extend_from_slice(&stock[4 * PAGE..]);
            if digest(&saved) != wired {
                return Err("unexpected wired image".into());
            }
            fs::write(work.join("scanner.return"), &saved[..capacity * PAGE])?;
        }
        if matches!(self, Self::Monitor) {
            fs::write(
                work.join("scanner.rf-budget"),
                monitored(root, work, "rf-budget")?,
            )?;
        }
        let radio = if dock {
            "dock"
        } else if matches!(self, Self::Budget) {
            "rf-budget"
        } else {
            "mixed-budget"
        };
        let mut approvals = Approvals::default();
        let mut returns = Approvals::default();
        for (feature, limit) in [("shared-spi", 24320), (radio, 40960)] {
            let package = self.package(root, work, feature, limit)?;
            let span = package.len().next_multiple_of(PAGE);
            let suffix = stock
                .get(span..)
                .ok_or("recovery image exceeds stock scanner")?;
            let identity = digest(&package);
            let mut installed = package.clone();
            installed.resize(span, 0xff);
            installed.extend_from_slice(suffix);
            let before = if feature == "dock" {
                stock_digest
            } else {
                wired
            };
            approvals.push(
                "Install",
                &package,
                before,
                digest(&installed),
                identity,
                capacity,
            )?;
            approvals.push(
                "Stock",
                &stock[..span],
                digest(suffix),
                stock_digest,
                identity,
                capacity,
            )?;
            if !saved.is_empty() {
                returns.push(
                    "Wired",
                    &saved[..span],
                    digest(suffix),
                    wired,
                    identity,
                    capacity,
                )?;
            }
            fs::write(work.join(format!("scanner.{feature}")), package)?;
        }
        approvals.entries.extend(returns.entries);
        approvals.hashes.extend(returns.hashes);
        let hashes = approvals.hashes.as_flattened();
        self.verify("catalogue.sha256", hashes)?;
        fs::write(work.join("catalogue.sha256"), hashes)?;
        Ok(approvals.table())
    }
}

fn replace(path: &Path, old: &str, new: &str) -> Result<()> {
    edit(path, |text| {
        if text.matches(old).count() != 1 {
            return Err(format!("expected one patch location in {}", path.display()).into());
        }
        Ok(text.replace(old, new))
    })
}

pub(super) fn prepare(root: &Path, work: &Path, source: Source<'_>) -> Result<()> {
    let work = work.canonicalize()?;
    let parent = match source {
        Source::Dock => "dock-catalogue",
        Source::Rehearsal(_) => "trial",
        Source::Monitor | Source::Budget => "scanner-budget",
    };
    scratch(&work, &[parent])?;
    let dock = source.is_dock()?;
    let mut table = source.catalogue(root, &work, dock)?;
    let loader = work.join("crates/dygma/half-loader/src/paged.rs");
    let neuron = work.join("firmware/dygma/defy/neuron-wireless/src");
    if dock {
        table.insert_str(0, "#[cfg(target_os = \"none\")]");
        replace(
            &loader,
            "const MAX_SPAN: usize = 10 * PAGE;",
            "const MAX_SPAN: usize = 13 * PAGE;",
        )?;
    }
    replace(&loader, "pub struct Plan {", &(table + "pub struct Plan {"))?;
    let name = "    let name = match target {";
    let run = "        return paged::run(buffers, driver, lines, bus, side, &dygma_half_loader::paged::BUDGET, delay).await;";
    let branch = if matches!(source, Source::Rehearsal(_)) {
        "    if target == Recovery::Update { return; }\n    if let Recovery::Half(side) = target {"
    } else {
        let anchor = "    let mut config = Config::default();";
        replace(
            &neuron.join("main.rs"),
            anchor,
            &format!(
                "    if core::hint::black_box(true) {{ loop {{ core::hint::spin_loop(); }} }}\n{anchor}"
            ),
        )?;
        "\n    if let Recovery::Half(side) = target\n        && core::hint::black_box(false)\n    {"
    };
    replace(
        &neuron.join("recovery.rs"),
        name,
        &format!("{branch}\n{run}\n    }}\n{name}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_preserves_page_and_body_digests() {
        for (size, capacity, expected) in [
            (
                4 * PAGE + CHUNK,
                10,
                "2e0200c7db5f704dd299c18f58a9bc5b9fcbb731280842b732f0e8271aeec4a9",
            ),
            (
                13 * PAGE,
                13,
                "653c37e6256e063dbc4da562f8e0af5b0575183b84f714439b394e7a01139544",
            ),
        ] {
            let package: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
            let mut approvals = Approvals::default();
            approvals
                .push(
                    "Install",
                    &package,
                    [0x11; 32],
                    [0x22; 32],
                    digest(&package),
                    capacity,
                )
                .unwrap();
            assert_eq!(approvals.hashes.len(), size.div_ceil(PAGE) + 4);
            assert_eq!(sha256(approvals.hashes.as_flattened()), expected);
            assert!(approvals.table().contains("operation: Operation::Install"));
        }
    }

    #[test]
    fn approval_rejects_out_of_range_images_before_recording_digests() {
        let mut approvals = Approvals::default();
        for (size, capacity) in [
            (4 * PAGE, 10),
            (10 * PAGE + CHUNK, 10),
            (13 * PAGE + CHUNK, 13),
        ] {
            assert!(
                approvals
                    .push("Stock", &vec![0; size], [0; 32], [0; 32], [0; 32], capacity)
                    .is_err()
            );
        }
        assert!(approvals.hashes.is_empty() && approvals.entries.is_empty());
    }
}
