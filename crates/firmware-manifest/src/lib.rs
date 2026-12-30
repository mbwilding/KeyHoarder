#![forbid(unsafe_code)]

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::Path};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<Version>,
    pub images: Vec<Image>,
    // Older desktop clients reject any entry in images without a .bin extension.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uf2: Vec<Image>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Image {
    pub name: String,
    pub version: Version,
    pub size: usize,
    pub sha256: String,
}

pub fn digest(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

impl Image {
    pub fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if self.size != bytes.len() || self.sha256 != digest(bytes) {
            return Err(format!(
                "{} failed verification. Refresh and retry.",
                self.name
            ));
        }
        Ok(())
    }
}

pub fn desktop_filename(os: &str, arch: &str, version: &str) -> Option<String> {
    let suffix = match (os, arch) {
        ("macos", "x86_64" | "aarch64") => "macos-universal.dmg",
        ("windows", "x86_64") => "windows-x86_64.exe",
        ("linux", "x86_64") => "linux-x86_64.AppImage",
        _ => return None,
    };
    Some(format!("KeyHoarder-{version}-{suffix}"))
}

pub fn filename(artifact: &str) -> String {
    let uf2 = keyboards::ALL
        .iter()
        .flat_map(|k| k.firmware)
        .flat_map(|f| f.components)
        .any(|c| c.artifact == artifact && c.part.build == keyboards::Build::Uf2);
    format!("{artifact}.{}", if uf2 { "uf2" } else { "bin" })
}

fn requires_bluetooth(artifact: &str) -> bool {
    keyboards::ALL
        .iter()
        .filter(|keyboard| keyboard.features.bluetooth)
        .flat_map(|keyboard| keyboard.firmware)
        .any(|f| f.artifact == artifact && f.controller.bluetooth_host(f.board))
}

impl Manifest {
    pub fn all_images(&self) -> impl Iterator<Item = &Image> {
        self.images.iter().chain(&self.uf2)
    }

    pub fn current() -> Self {
        Self {
            version: Version::parse(keyboards::VERSION).unwrap(),
            desktop: None,
            images: Vec::new(),
            uf2: Vec::new(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let release: Self =
            serde_json::from_slice(bytes).map_err(|_| "Invalid firmware manifest.")?;
        if release
            .desktop
            .as_ref()
            .is_some_and(|v| v > &release.version || !v.pre.is_empty() || !v.build.is_empty())
        {
            return Err("Invalid desktop version.".into());
        }
        if release.all_images().next().is_none() {
            return Err("Empty firmware manifest.".into());
        }
        for (images, suffix) in [(&release.images, ".bin"), (&release.uf2, ".uf2")] {
            for (i, image) in images.iter().enumerate() {
                if !image.name.ends_with(suffix)
                    || !image
                        .name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                    || image.size == 0
                    || image.size > 512 * 1024
                    || image.sha256.len() != 64
                    || !image.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                    || image.version > release.version
                    || images[..i].iter().any(|other| other.name == image.name)
                {
                    return Err("Invalid firmware image details.".into());
                }
            }
        }
        Ok(release)
    }

    pub fn image(&self, artifact: &str) -> Result<&Image, String> {
        let name = filename(artifact);
        self.all_images()
            .find(|image| image.name == name)
            .ok_or_else(|| format!("Missing firmware image {name}."))
    }

    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.all_images()
            .map(|image| image.name.as_str())
            .chain(["manifest.json", "SHA256SUMS"])
    }

    pub fn build_image<E: From<String>>(
        &mut self,
        artifact: &str,
        previous: Option<&Manifest>,
        mut build: impl FnMut(Option<u64>) -> Result<Vec<u8>, E>,
    ) -> Result<Vec<u8>, E> {
        let previous = previous
            .and_then(|old| old.image(artifact).ok())
            .filter(|old| {
                old.version.major == self.version.major
                    && old.version.minor == self.version.minor
                    && old.version.patch != 0
                    && old.version < self.version
            });
        let mut bytes = build(previous.map(|old| old.version.patch))?;
        let mut version = &self.version;
        if let Some(old) = previous {
            if old.verify(&bytes).is_ok() {
                version = &old.version;
            } else {
                bytes = build(None)?;
            }
        }
        let name = filename(artifact);
        let stamp = version.to_string();
        let pages;
        let (images, program) = if name.ends_with(".uf2") {
            pages = bytes
                .as_chunks::<512>()
                .0
                .iter()
                .flat_map(|page| &page[32..288])
                .copied()
                .collect::<Vec<_>>();
            (&mut self.uf2, pages.as_slice())
        } else {
            (&mut self.images, bytes.as_slice())
        };
        if !program.windows(stamp.len()).any(|s| s == stamp.as_bytes()) {
            return Err(format!("{artifact} does not contain version {version}").into());
        }
        let service = config_protocol::gatt::SERVICE_ADVERTISEMENT;
        if requires_bluetooth(artifact) && !program.windows(service.len()).any(|s| s == service) {
            return Err(
                format!("{artifact} is missing the Bluetooth configuration service").into(),
            );
        }
        images.push(Image {
            name,
            version: version.clone(),
            size: bytes.len(),
            sha256: digest(&bytes),
        });
        Ok(bytes)
    }

    pub fn check_release(&self, previous: &Manifest) -> Result<(), String> {
        if self.version < previous.version {
            return Err("The published release is newer than this run.".into());
        }
        if self.version == previous.version && self != previous {
            return Err("This version has already been published with different firmware.".into());
        }
        Ok(())
    }

    pub fn metadata(&self) -> [(&'static str, String); 2] {
        let json = serde_json::to_string_pretty(self).unwrap() + "\n";
        let mut sums = format!("{}  manifest.json\n", digest(json.as_bytes()));
        for image in self.all_images() {
            writeln!(sums, "{}  {}", image.sha256, image.name).unwrap();
        }
        [("manifest.json", json), ("SHA256SUMS", sums)]
    }

    pub fn verify_directory(dir: &Path) -> Result<Self, String> {
        let read = |name: &str| fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
        let release = Self::parse(&read("manifest.json")?)?;
        if release.all_images().count() != keyboards::install_artifacts().count() {
            return Err("Firmware catalogue does not match this build.".into());
        }
        for id in keyboards::install_artifacts() {
            let image = release.image(id)?;
            image.verify(&read(&image.name)?)?;
        }
        for (name, expected) in release.metadata() {
            if read(name)? != expected.as_bytes() {
                return Err(format!(
                    "Firmware does not match {name}. Run cargo xtask web-firmware."
                ));
            }
        }
        Ok(release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(version: &str, previous: Option<&Manifest>, inputs: [&str; 2]) -> Manifest {
        let version = Version::parse(version).unwrap();
        let mut result = Manifest {
            version: version.clone(),
            desktop: None,
            images: Vec::new(),
            uf2: Vec::new(),
        };
        for (id, input) in ["controller", "scanner"].into_iter().zip(inputs) {
            result
                .build_image(id, previous, |run| {
                    let mut stamp = version.clone();
                    if let Some(run) = run {
                        stamp.patch = run;
                    }
                    Ok::<_, String>(format!("{id} {input} {stamp}").into_bytes())
                })
                .unwrap();
        }
        result
    }

    #[test]
    fn publish_only_changed_images_even_after_skipped_versions() {
        let old = build("0.1.9", None, ["a", "b"]);
        let same = build("0.1.10", Some(&old), ["a", "b"]);
        assert_eq!(same.images, old.images);
        let one = build("0.1.12", Some(&same), ["a", "new"]);
        assert_eq!(
            one.image("controller").unwrap(),
            old.image("controller").unwrap()
        );
        assert_eq!(one.image("scanner").unwrap().version, one.version);
        let shared = build("0.1.13", Some(&one), ["both", "both"]);
        assert!(shared.images.iter().all(|i| i.version == shared.version));
        let minor = build("0.2.14", Some(&shared), ["both", "both"]);
        assert!(minor.images.iter().all(|i| i.version == minor.version));
    }

    #[test]
    fn bluetooth_hosts_must_advertise_configuration() {
        let mut release = build("0.1.55", None, ["a", "b"]);
        let defy = "dygma-defy-neuron-wireless";
        let corne = "foostan-corne-mini-36-left";
        assert!(requires_bluetooth(defy));
        assert!(requires_bluetooth(corne));
        assert!(!requires_bluetooth("dygma-defy-neuron-wireless-keyscanner"));
        assert!(!requires_bluetooth("foostan-corne-mini-36-right"));
        assert!(!requires_bluetooth("dygma-defy-wired-neuron"));

        let mut raw = b"0.1.55".to_vec();
        let missing = release.build_image(defy, None, |_| Ok::<_, String>(raw.clone()));
        assert!(missing.unwrap_err().contains("Bluetooth configuration"));
        let service = config_protocol::gatt::SERVICE_ADVERTISEMENT;
        raw.extend_from_slice(&service);
        release
            .build_image(defy, None, |_| Ok::<_, String>(raw.clone()))
            .unwrap();

        let mut uf2 = vec![0; 1024];
        uf2[32..38].copy_from_slice(b"0.1.55");
        uf2[320..338].copy_from_slice(&service);
        let missing = release.build_image(corne, None, |_| Ok::<_, String>(uf2.clone()));
        assert!(missing.unwrap_err().contains("Bluetooth configuration"));
        uf2[280..288].copy_from_slice(&service[..8]);
        uf2[544..554].copy_from_slice(&service[8..]);
        release
            .build_image(corne, None, |_| Ok::<_, String>(uf2.clone()))
            .unwrap();
    }

    #[test]
    fn uf2_keeps_legacy_images_binary_only_and_reuses_unchanged_versions() {
        let id = "dygma-defy-wired-neuron";
        let mut old = build("0.1.55", None, ["a", "b"]);
        let mut blocks = vec![0; 1024];
        blocks[285..288].copy_from_slice(b"0.1");
        blocks[544..547].copy_from_slice(b".55");
        old.build_image(id, None, |_| Ok::<_, String>(blocks.clone()))
            .unwrap();
        let json = old.metadata()[0].1.clone();
        assert!(old.images.iter().all(|i| i.name.ends_with(".bin")));
        assert_eq!(old.uf2[0].name, "dygma-defy-wired-neuron.uf2");
        assert_eq!(Manifest::parse(json.as_bytes()).unwrap(), old);
        assert!(Manifest::parse(json.replace(".uf2", ".bin").as_bytes()).is_err());
        let mut next = build("0.1.56", Some(&old), ["a", "b"]);
        next.build_image(id, Some(&old), |run| {
            assert_eq!(run, Some(55));
            Ok::<_, String>(blocks.clone())
        })
        .unwrap();
        assert_eq!(old.uf2, next.uf2);
    }

    #[test]
    fn an_optional_desktop_version_is_independent_of_the_firmware_versions() {
        let mut m = build("0.1.57", None, ["controller", "scanner"]);
        assert_eq!(
            Manifest::parse(m.metadata()[0].1.as_bytes())
                .unwrap()
                .desktop,
            None
        );
        m.desktop = Some(Version::new(0, 1, 55));
        assert_eq!(Manifest::parse(m.metadata()[0].1.as_bytes()).unwrap(), m);
        m.desktop = Some(Version::new(0, 1, 58));
        assert!(Manifest::parse(m.metadata()[0].1.as_bytes()).is_err());
    }

    #[test]
    fn repeated_release_must_match() {
        let old = build("0.1.42", None, ["one", "two"]);
        let repeat = build("0.1.42", Some(&old), ["one", "two"]);
        repeat.check_release(&old).unwrap();
        assert!(
            build("0.1.42", Some(&old), ["other", "two"])
                .check_release(&old)
                .is_err()
        );
        assert!(
            build("0.1.41", None, ["one", "two"])
                .check_release(&old)
                .is_err()
        );
    }

    #[test]
    fn refuses_wrong_versions_and_invalid_manifests() {
        let mut release = build("0.1.42", None, ["one", "two"]);
        assert!(
            release
                .build_image("other", None, |_| Ok::<_, String>(b"0.1.41".to_vec()))
                .is_err()
        );
        let json = &release.metadata()[0].1;
        assert_eq!(&Manifest::parse(json.as_bytes()).unwrap(), &release);
        for invalid in [
            json.replace("scanner.bin", "controller.bin"),
            json.replace("scanner.bin", "../escape.bin"),
            json.replace(&release.images[0].sha256, "garbage"),
            json.replacen("0.1.42", "0.1.41", 1),
        ] {
            assert!(Manifest::parse(invalid.as_bytes()).is_err());
        }
        let image = release.image("controller").unwrap();
        image.verify(b"controller one 0.1.42").unwrap();
        assert!(image.verify(b"controller one 0.1.4").is_err());
        assert!(image.verify(b"controller two 0.1.42").is_err());
    }
}
