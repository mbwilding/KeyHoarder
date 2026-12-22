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
        let payload = match target.profile.driver {
            Driver::FocusN2 => {
                let controller = Image::from_bin(&bytes).map_err(|e| e.text())?;
                stock_script(&controller).map_err(|e| e.text())?;
                let scanner = read(
                    target
                        .profile
                        .scanner_artifact
                        .ok_or("Missing scanner profile.")?,
                )
                .await?;
                dygma::focus::validate(&scanner)?;
                Payload::Focus {
                    controller,
                    scanner,
                }
            }
            Driver::Stm32Dfu => {
                dfu::validate(target, &bytes)?;
                Payload::Dfu(bytes)
            }
        };
        Ok(Self { target, payload })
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
