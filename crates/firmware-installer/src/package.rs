use crate::{Driver, Target, dfu, dygma};
use neuron_loader::{Image, stock_script};
use sha2::{Digest, Sha256};

mod hosted;

pub struct Package {
    pub(crate) target: Target,
    payload: Payload,
    pub(crate) digest: [u8; 32],
    pub(crate) local: bool,
}

enum Payload {
    Focus { controller: Image, scanner: Vec<u8> },
    Dfu(Vec<u8>),
}

impl Package {
    pub fn from_files(
        target: Target,
        bytes: Vec<u8>,
        scanner: Option<Vec<u8>>,
    ) -> Result<Self, String> {
        Self::assemble(target, bytes, scanner, true)
    }

    pub fn check_neuron(target: Target, bytes: &[u8]) -> Result<Image, String> {
        let image = Image::from_bin(bytes)
            .map_err(|_| "Choose a valid KeyHoarder firmware file for your Neuron.")?;
        if target.profile.driver != Driver::FocusN2
            || ![
                target.keyboard.vendor,
                target.keyboard.model,
                target.firmware.board,
            ]
            .iter()
            .all(|id| bytes.windows(id.len()).any(|w| w == id.as_bytes()))
        {
            return Err(format!(
                "Choose the Neuron firmware file for your {}.",
                target.keyboard.name
            ));
        }
        Ok(image)
    }

    fn assemble(
        target: Target,
        bytes: Vec<u8>,
        scanner: Option<Vec<u8>>,
        local: bool,
    ) -> Result<Self, String> {
        let mut hash = Sha256::new();
        hash.update(Sha256::digest(&bytes));
        if let Some(part) = &scanner {
            hash.update(Sha256::digest(part));
        }
        let payload = match target.profile.driver {
            Driver::FocusN2 => {
                let controller = Self::check_neuron(target, &bytes)?;
                stock_script(&controller).map_err(|e| e.text())?;
                let scanner = scanner.ok_or("Choose the matching file for both halves.")?;
                dygma::focus::validate(&scanner)?;
                Payload::Focus {
                    controller,
                    scanner,
                }
            }
            Driver::Stm32Dfu => {
                if scanner.is_some() {
                    return Err("Choose just one firmware file for this keyboard.".into());
                }
                dfu::validate(target, &bytes)?;
                Payload::Dfu(bytes)
            }
        };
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

    pub fn focus(&self, target: Target) -> Result<(&Image, &[u8]), String> {
        match &self.payload {
            Payload::Focus {
                controller,
                scanner,
            } if self.target == target => Ok((controller, scanner)),
            _ => Err("Wrong Focus firmware package.".into()),
        }
    }

    pub fn dfu(&self, target: Target) -> Result<&[u8], String> {
        match &self.payload {
            Payload::Dfu(bytes) if self.target == target => Ok(bytes),
            _ => Err("Wrong DFU firmware package.".into()),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_files_require_the_right_controller_and_scanner() {
        let Some(dir) = option_env!("KEYHOARDER_WEB_FIRMWARE") else {
            return;
        };
        let read = |name: &str| {
            std::fs::read(std::path::Path::new(dir).join(format!("{name}.bin"))).unwrap()
        };
        for t in crate::targets() {
            let bytes = read(t.firmware.artifact);
            let scanner = t.profile.scanner_artifact.map(read);
            let package = Package::from_files(t, bytes.clone(), scanner.clone()).unwrap();
            assert!(package.local);
            for other in crate::targets().filter(|o| o.keyboard.model != t.keyboard.model) {
                assert!(
                    Package::from_files(
                        other,
                        bytes.clone(),
                        other.profile.scanner_artifact.map(read)
                    )
                    .is_err()
                );
            }
            if let Some(mut scanner) = scanner {
                assert!(Package::from_files(t, bytes.clone(), None).is_err());
                let mut pending =
                    crate::restore::Pending::new(t, [123, 456], &Default::default()).unwrap();
                assert!(!pending.matches(&package));
                pending.bind(&package);
                assert!(pending.matches(&package));
                let hosted =
                    embassy_futures::block_on(Package::from_directory(t, dir.as_ref())).unwrap();
                pending.bind(&hosted);
                assert!(!pending.needs_files());
                assert!(pending.matches(&hosted) && pending.matches(&package));
                let mut changed = bytes.clone();
                changed[1200] ^= 1;
                assert!(
                    !pending
                        .matches(&Package::from_files(t, changed, Some(scanner.clone())).unwrap())
                );
                scanner[4500] ^= 1;
                assert!(Package::from_files(t, bytes, Some(scanner)).is_err());
            }
        }
    }

    #[test]
    fn check_web_firmware() {
        let Some(dir) = option_env!("KEYHOARDER_WEB_FIRMWARE") else {
            return;
        };
        for target in crate::targets() {
            let package =
                embassy_futures::block_on(Package::from_directory(target, dir.as_ref())).unwrap();
            for other in crate::targets() {
                assert_eq!(
                    package.dfu(other).is_ok(),
                    target == other && target.profile.driver == Driver::Stm32Dfu
                );
                assert_eq!(
                    package.focus(other).is_ok(),
                    target == other && target.profile.driver == Driver::FocusN2
                );
            }
        }
    }
}

#[cfg(all(test, feature = "hosted-firmware", not(target_arch = "wasm32")))]
#[test]
#[ignore = "requires the live firmware service"]
fn published_packages_match_their_targets() {
    for target in crate::targets() {
        let pkg = embassy_futures::block_on(Package::download(target)).unwrap();
        match target.profile.driver {
            Driver::Stm32Dfu => {
                pkg.dfu(target).unwrap();
            }
            Driver::FocusN2 => {
                let bytes = embassy_futures::block_on(Package::controller_bytes(target)).unwrap();
                assert!(
                    Package::check_neuron(target, &bytes).unwrap().bytes()
                        == pkg.focus(target).unwrap().0.bytes()
                );
            }
        }
    }
}
