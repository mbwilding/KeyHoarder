#![forbid(unsafe_code)]

use keyboards::{Firmware, Keyboard};
use sha2::{Digest, Sha256};

mod hosted;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use firmware_manifest::{desktop_filename, filename};
pub use hosted::{Hosted, Versions};
pub use keyboards::InstallDriver as Driver;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub keyboard: &'static Keyboard,
    pub firmware: &'static Firmware,
    pub profile: keyboards::FirstInstall,
}

pub fn targets() -> impl Iterator<Item = Target> {
    keyboards::ALL.iter().flat_map(|keyboard| {
        keyboard.firmware.iter().filter_map(move |firmware| {
            Some(Target {
                keyboard,
                firmware,
                profile: firmware.first_install?,
            })
        })
    })
}

impl Target {
    pub fn loader(self) -> (u16, u16) {
        self.profile.loader_usb.into()
    }
    pub fn usb(self) -> (u16, u16) {
        (self.keyboard.usb_vendor, self.keyboard.usb_product)
    }
}

pub trait Validate: Sized {
    fn validate(
        target: Target,
        controller: Vec<u8>,
        scanner: Option<Vec<u8>>,
    ) -> Result<Self, String>;
}

pub struct Bundle<P> {
    target: Target,
    payload: P,
    digest: [u8; 32],
    local: bool,
}

impl<P: Validate> Bundle<P> {
    pub fn target(&self) -> Target {
        self.target
    }
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
    pub fn local(&self) -> bool {
        self.local
    }

    pub fn payload(&self, target: Target) -> Result<&P, String> {
        if self.target != target {
            return Err("The selected firmware is for another keyboard.".into());
        }
        Ok(&self.payload)
    }

    pub fn from_files(
        target: Target,
        controller: Vec<u8>,
        scanner: Option<Vec<u8>>,
    ) -> Result<Self, String> {
        Self::assemble(target, controller, scanner, true)
    }

    fn assemble(
        target: Target,
        controller: Vec<u8>,
        scanner: Option<Vec<u8>>,
        local: bool,
    ) -> Result<Self, String> {
        if scanner.is_some() != target.profile.scanner_artifact.is_some() {
            return Err(if scanner.is_some() {
                "Choose just one firmware file for this keyboard."
            } else {
                "Choose the matching file for both halves."
            }
            .into());
        }
        let mut hash = Sha256::new();
        hash.update(Sha256::digest(&controller));
        if let Some(part) = &scanner {
            hash.update(Sha256::digest(part));
        }
        let payload = P::validate(target, controller, scanner)?;
        Ok(Self {
            target,
            payload,
            digest: hash.finalize().into(),
            local,
        })
    }

    pub fn hosted() -> bool {
        cfg!(feature = "hosted-firmware")
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn from_directory(target: Target, dir: &std::path::Path) -> Result<Self, String> {
        let manifest = firmware_manifest::Manifest::verify_directory(dir)?;
        let read = |id| {
            let image = manifest.image(id)?;
            let bytes = std::fs::read(dir.join(&image.name)).map_err(|e| e.to_string())?;
            image.verify(&bytes)?;
            Ok::<_, String>(bytes)
        };
        let controller = read(target.firmware.artifact)?;
        let scanner = target.profile.scanner_artifact.map(read).transpose()?;
        Self::assemble(target, controller, scanner, false)
    }
}
