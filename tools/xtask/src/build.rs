use crate::{Result, dygma, firmware, image};
use firmware_installer::workflow;
use keyboards::{Build, Component, Firmware, Keyboard};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Job<'a> {
    root: &'a Path,
    keyboard: &'static Keyboard,
    firmware: &'static Firmware,
    target: PathBuf,
}

impl<'a> Job<'a> {
    pub fn new(root: &'a Path, keyboard: &'static Keyboard, firmware: &'static Firmware) -> Self {
        let target =
            root.join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
        Self {
            root,
            keyboard,
            firmware,
            target,
        }
    }
    fn directory(&self) -> PathBuf {
        self.target.join(self.firmware.target()).join("release")
    }
    pub fn local(&self, extra: &[&str]) -> Result<()> {
        firmware::controller(self.root, self.keyboard, self.firmware, extra, None)?;
        for image in self
            .firmware
            .images()
            .filter(|image| image.artifact != self.firmware.artifact)
        {
            let bytes = self.release(image, None)?;
            let path = self
                .directory()
                .join(firmware_manifest::filename(image.artifact));
            fs::write(&path, bytes)?;
            println!("Built {}", path.display());
        }
        Ok(())
    }
    pub fn release(&self, component: &Component, run: Option<u64>) -> Result<Vec<u8>> {
        let id = format!("{}/{}", self.keyboard.vendor, self.keyboard.directory);
        let artifact = component.artifact;
        match component.part.build {
            Build::Sealed => dygma::trial::web_controller(self.root, &id, run),
            build @ Build::Companion { .. } => {
                let dir = self.target.join("controllers").join(self.firmware.artifact);
                dygma::companion(self.root, &dir, &id, build, run)
            }
            build => {
                firmware::controller(self.root, self.keyboard, self.firmware, &[], run)?;
                if build == Build::Application {
                    return image::application_image(&fs::read(self.directory().join(artifact))?);
                }
                let bytes = fs::read(self.directory().join(firmware_manifest::filename(artifact)))?;
                if self.firmware.paired_uf2() {
                    return Ok(workflow::verify_paired(bytes, artifact)?);
                }
                Ok(bytes)
            }
        }
    }
}
