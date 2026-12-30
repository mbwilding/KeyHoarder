use crate::{Driver, Target, dfu, dygma};
use dygma_neuron_loader::Image;

pub type Package = firmware_bundle::Bundle<Payload>;

pub enum Payload {
    Focus { controller: Image, scanner: Vec<u8> },
    Wired { uf2: Vec<u8>, scanner: Vec<u8> },
    Dfu(Vec<u8>),
}

impl firmware_bundle::Validate for Payload {
    fn validate(target: Target, bytes: Vec<u8>, scanner: Option<Vec<u8>>) -> Result<Self, String> {
        match target.profile.driver {
            Driver::FocusN2 => {
                let controller = dygma::check_neuron(target, &bytes)?;
                let scanner = scanner.ok_or("Choose the matching file for both halves.")?;
                dygma::focus::validate(&scanner)?;
                Ok(Self::Focus {
                    controller,
                    scanner,
                })
            }
            Driver::FocusUf2 => {
                dygma::uf2::validate(target, &bytes)?;
                let scanner = scanner.ok_or("Choose the file for both halves.")?;
                dygma::focus::validate_scanner(&scanner, true)?;
                Ok(Self::Wired {
                    uf2: bytes,
                    scanner,
                })
            }
            Driver::Stm32Dfu => {
                dfu::validate(target, &bytes)?;
                Ok(Self::Dfu(bytes))
            }
        }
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
            std::fs::read(std::path::Path::new(dir).join(crate::filename(name))).unwrap()
        };
        for t in crate::targets() {
            let bytes = read(t.firmware.artifact);
            let scanner = t.profile.scanner_artifact.map(read);
            let package = Package::from_files(t, bytes.clone(), scanner.clone()).unwrap();
            assert!(package.local());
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
                for other in crate::targets().filter(|other| other != &t) {
                    if let Some(file) = other.profile.scanner_artifact {
                        assert!(Package::from_files(t, bytes.clone(), Some(read(file))).is_err());
                    }
                }
                if t.profile.driver == Driver::FocusUf2 {
                    let mut broken = bytes.clone();
                    broken[12] ^= 1;
                    assert!(Package::from_files(t, broken, Some(scanner.clone())).is_err());
                    scanner[4500] ^= 1;
                    assert!(Package::from_files(t, bytes, Some(scanner)).is_err());
                    continue;
                }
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
            if target.profile.driver == Driver::FocusN2 {
                let (controller, _) = dygma::images(&package, target).unwrap();
                dygma::simulate(controller, |_, _, _| {}).unwrap();
            }
            for other in crate::targets() {
                assert_eq!(
                    dfu::image(&package, other).is_ok(),
                    target == other && target.profile.driver == Driver::Stm32Dfu
                );
                assert_eq!(
                    dygma::images(&package, other).is_ok(),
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
        let hosted = embassy_futures::block_on(crate::Hosted::load(target)).unwrap();
        let versions = hosted.versions().unwrap().unwrap();
        assert_eq!(
            versions.scanner.is_some(),
            target.profile.scanner_artifact.is_some()
        );
        let pkg = embassy_futures::block_on(hosted.download()).unwrap();
        match target.profile.driver {
            Driver::Stm32Dfu => {
                dfu::image(&pkg, target).unwrap();
            }
            Driver::FocusUf2 => {
                assert!(matches!(pkg.payload(target), Ok(Payload::Wired { .. })));
            }
            Driver::FocusN2 => {
                let bytes = embassy_futures::block_on(hosted.scanner_bytes()).unwrap();
                assert!(bytes == dygma::images(&pkg, target).unwrap().1);
            }
        }
    }
}
