use crate::{Driver, Target, dfu, dygma};
use neuron_loader::{Image, stock_script};
use sha2::{Digest, Sha256};

include!(concat!(env!("OUT_DIR"), "/images.rs"));

struct Asset {
    name: &'static str,
    size: usize,
    sha256: [u8; 32],
}

impl Asset {
    fn find(artifact: &str) -> Result<&'static Self, String> {
        let name = format!("{artifact}.bin");
        IMAGES
            .iter()
            .find(|a| a.name == name)
            .ok_or_else(|| format!("Missing firmware image {name}."))
    }

    fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() != self.size || Sha256::digest(bytes).as_slice() != self.sha256 {
            return Err(format!(
                "{} failed verification. Refresh the page and retry.",
                self.name
            ));
        }
        Ok(())
    }
}

pub struct Package {
    target: Target,
    payload: Payload,
    pub(crate) local: Option<[u8; 32]>,
}

enum Payload {
    Focus { controller: Image, scanner: Vec<u8> },
    Dfu(Vec<u8>),
}

impl Package {
    async fn load(
        target: Target,
        fetch: impl AsyncFn(&Asset) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        let read = async |artifact: &str| {
            let asset = Asset::find(artifact)?;
            let bytes = fetch(asset).await?;
            asset.verify(&bytes)?;
            Ok::<_, String>(bytes)
        };
        let bytes = read(target.firmware.artifact).await?;
        let scanner = match target.profile.scanner_artifact {
            Some(id) => Some(read(id).await?),
            None => None,
        };
        Self::assemble(target, bytes, scanner, None)
    }

    pub fn from_files(
        target: Target,
        bytes: Vec<u8>,
        scanner: Option<Vec<u8>>,
    ) -> Result<Self, String> {
        let mut hash = Sha256::new();
        hash.update(Sha256::digest(&bytes));
        if let Some(part) = &scanner {
            hash.update(Sha256::digest(part));
        }
        Self::assemble(target, bytes, scanner, Some(hash.finalize().into()))
    }

    pub fn check_neuron(target: Target, bytes: &[u8]) -> Result<Image, String> {
        let image = Image::from_bin(bytes).map_err(|e| e.text())?;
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
                "Choose the {} controller image for {}.",
                target.firmware.board, target.keyboard.name
            ));
        }
        Ok(image)
    }

    fn assemble(
        target: Target,
        bytes: Vec<u8>,
        scanner: Option<Vec<u8>>,
        local: Option<[u8; 32]>,
    ) -> Result<Self, String> {
        let payload = match target.profile.driver {
            Driver::FocusN2 => {
                let controller = Self::check_neuron(target, &bytes)?;
                stock_script(&controller).map_err(|e| e.text())?;
                let scanner = scanner.ok_or("Choose the matching keyscanner image.")?;
                dygma::focus::validate(&scanner)?;
                Payload::Focus {
                    controller,
                    scanner,
                }
            }
            Driver::Stm32Dfu => {
                if scanner.is_some() {
                    return Err("DFU requires only one image.".into());
                }
                dfu::validate(target, &bytes)?;
                Payload::Dfu(bytes)
            }
        };
        Ok(Self {
            target,
            payload,
            local,
        })
    }

    pub fn hosted() -> bool {
        cfg!(not(target_arch = "wasm32")) || !IMAGES.is_empty()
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

    #[cfg(target_arch = "wasm32")]
    pub async fn controller_bytes(target: Target) -> Result<Vec<u8>, String> {
        let asset = Asset::find(target.firmware.artifact)?;
        let bytes = asset.download().await?;
        asset.verify(&bytes)?;
        Ok(bytes)
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn download(target: Target) -> Result<Self, String> {
        Self::load(target, Asset::download).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn from_directory(target: Target, dir: &std::path::Path) -> Result<Self, String> {
        Self::load(target, async |asset| {
            std::fs::read(dir.join(asset.name)).map_err(|e| e.to_string())
        })
        .await
    }
}

#[cfg(target_arch = "wasm32")]
impl Asset {
    async fn download(&self) -> Result<Vec<u8>, String> {
        use js_sys::{Array, Promise, Uint8Array};
        use wasm_bindgen::JsCast;
        use wasm_bindgen_futures::JsFuture;
        use web_sys::Response;

        let window = web_sys::window().ok_or("No browser window.")?;
        let version = u64::from_be_bytes(self.sha256[..8].try_into().unwrap());
        let url = format!("/firmware/{}?v={version:016x}", self.name);
        let fail = || {
            format!(
                "Could not download {}. Check your connection and retry.",
                self.name
            )
        };
        let timeout = crate::web::deadline(20_000);
        let fetch = window.fetch_with_str(&url);
        let response: Response = JsFuture::from(Promise::race(&Array::of2(&fetch, &timeout)))
            .await
            .map_err(|_| fail())?
            .unchecked_into();
        if !response.ok() {
            return Err(fail());
        }
        let body = response.array_buffer().map_err(|_| fail())?;
        let bytes = JsFuture::from(Promise::race(&Array::of2(&body, &timeout)))
            .await
            .map_err(|_| fail())?;
        Ok(Uint8Array::new(&bytes).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_and_substituted_images() {
        let asset = Asset {
            name: "test.bin",
            size: 3,
            sha256: Sha256::digest(b"abc").into(),
        };
        assert!(asset.verify(b"abc").is_ok());
        assert!(asset.verify(b"ab").is_err());
        assert!(asset.verify(b"abd").is_err());
    }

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
            assert!(package.local.is_some());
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
                pending.local = package.local;
                assert!(pending.matches(&package));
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
        assert_eq!(IMAGES.len(), keyboards::install_artifacts().count());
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

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::time::Duration;

    fn checksum(sums: &str, name: &str) -> Result<[u8; 32], String> {
        let mut matches = sums.lines().filter_map(|line| {
            let (hex, file) = line.split_once("  ")?;
            (file == name).then_some(hex)
        });
        let fail = || format!("Missing or invalid checksum for {name}.");
        let hex = matches.next().ok_or_else(fail)?;
        if matches.next().is_some()
            || hex.len() != 64
            || !hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(fail());
        }
        let mut result = [0; 32];
        for (i, byte) in result.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| fail())?;
        }
        Ok(result)
    }

    impl Package {
        pub async fn controller_bytes(target: Target) -> Result<Vec<u8>, String> {
            reader()?(target.firmware.artifact)
        }
        pub async fn download(target: Target) -> Result<Self, String> {
            let read = reader()?;
            let controller = read(target.firmware.artifact)?;
            let scanner = target.profile.scanner_artifact.map(read).transpose()?;
            Self::assemble(target, controller, scanner, None)
        }
    }
    fn reader() -> Result<impl Fn(&str) -> Result<Vec<u8>, String>, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let get = move |path: &str| {
            let fail = || format!("Could not download {path}. Check your connection and retry.");
            let mut response = agent
                .get(format!("https://keyhoarder.com/firmware/{path}"))
                .call()
                .map_err(|_| fail())?;
            if response.status() != 200 {
                return Err(fail());
            }
            response
                .body_mut()
                .with_config()
                .limit(512 * 1024)
                .read_to_vec()
                .map_err(|_| fail())
        };
        let sums =
            String::from_utf8(get("SHA256SUMS")?).map_err(|_| "Invalid firmware checksums.")?;
        Ok(move |id: &str| {
            let name = format!("{id}.bin");
            let expected = checksum(&sums, &name)?;
            let version = u64::from_be_bytes(expected[..8].try_into().unwrap());
            let bytes = get(&format!("{name}?v={version:016x}"))?;
            if Sha256::digest(&bytes).as_slice() != expected {
                return Err(format!("{name} failed verification. Please retry."));
            }
            Ok(bytes)
        })
    }

    #[test]
    fn requires_one_exact_checksum_for_the_selected_file() {
        let sum = format!("{}  board.bin", "ab".repeat(32));
        assert_eq!(checksum(&sum, "board.bin").unwrap(), [0xab; 32]);
        assert!(checksum(&sum, "other.bin").is_err());
        assert!(checksum(&format!("{sum}\n{sum}"), "board.bin").is_err());
        assert!(checksum(&sum.replace("ab", "gg"), "board.bin").is_err());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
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
