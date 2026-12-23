#![forbid(unsafe_code)]

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::Path};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub images: Vec<Image>,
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

impl Manifest {
    pub fn current() -> Self {
        Self {
            version: Version::parse(keyboards::VERSION).unwrap(),
            images: Vec::new(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let release: Self =
            serde_json::from_slice(bytes).map_err(|_| "Invalid firmware manifest.")?;
        if release.images.is_empty() {
            return Err("Empty firmware manifest.".into());
        }
        for (i, image) in release.images.iter().enumerate() {
            if !image.name.ends_with(".bin")
                || !image
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                || image.size == 0
                || image.size > 512 * 1024
                || image.sha256.len() != 64
                || !image.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || image.version > release.version
                || release.images[..i]
                    .iter()
                    .any(|other| other.name == image.name)
            {
                return Err("Invalid firmware image details.".into());
            }
        }
        Ok(release)
    }

    pub fn image(&self, artifact: &str) -> Result<&Image, String> {
        let name = format!("{artifact}.bin");
        self.images
            .iter()
            .find(|image| image.name == name)
            .ok_or_else(|| format!("Missing firmware image {name}."))
    }

    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.images
            .iter()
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
        let stamp = version.to_string();
        if !bytes.windows(stamp.len()).any(|s| s == stamp.as_bytes()) {
            return Err(format!("{artifact} does not contain version {version}").into());
        }
        self.images.push(Image {
            name: format!("{artifact}.bin"),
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
        for image in &self.images {
            writeln!(sums, "{}  {}", image.sha256, image.name).unwrap();
        }
        [("manifest.json", json), ("SHA256SUMS", sums)]
    }

    pub fn verify_directory(dir: &Path) -> Result<Self, String> {
        let read = |name: &str| fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
        let release = Self::parse(&read("manifest.json")?)?;
        if release.images.len() != keyboards::install_artifacts().count() {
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
            images: Vec::new(),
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
