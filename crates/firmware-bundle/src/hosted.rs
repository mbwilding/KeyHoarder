use super::{Bundle, Target, Validate};
use firmware_manifest::{Manifest, digest};
use semver::Version;

pub struct Hosted {
    target: Target,
    catalogue: Catalogue,
}

#[derive(Clone)]
pub struct Versions {
    pub controller: Version,
    pub scanner: Option<Version>,
}

enum Catalogue {
    Release(Manifest),
    Checksums(String),
}

impl Catalogue {
    async fn load() -> Result<Self, String> {
        #[cfg(all(feature = "hosted-firmware", packaged_firmware, target_arch = "wasm32"))]
        let manifest = Some(include_bytes!(concat!(env!("OUT_DIR"), "/manifest.json")).to_vec());
        #[cfg(not(all(feature = "hosted-firmware", packaged_firmware, target_arch = "wasm32")))]
        let manifest = get("manifest.json").await?;
        match manifest {
            Some(bytes) => Manifest::parse(&bytes).map(Self::Release),
            None => String::from_utf8(download("SHA256SUMS").await?)
                .map(Self::Checksums)
                .map_err(|_| "Invalid firmware checksums.".into()),
        }
    }

    async fn read(&self, id: &str) -> Result<Vec<u8>, String> {
        let name = firmware_manifest::filename(id);
        let (hash, size) = match self {
            Self::Release(release) => {
                let image = release.image(id)?;
                (image.sha256.as_str(), Some(image.size))
            }
            Self::Checksums(sums) => (checksum(sums, &name)?, None),
        };
        let bytes = download(&format!("{name}?v={}", &hash[..16])).await?;
        if size.is_some_and(|n| n != bytes.len()) || !hash.eq_ignore_ascii_case(&digest(&bytes)) {
            return Err(format!("{name} failed verification. Refresh and retry."));
        }
        Ok(bytes)
    }
}

impl Hosted {
    pub async fn halves(artifacts: [&str; 2]) -> Result<[Vec<u8>; 2], String> {
        let catalogue = Catalogue::load().await?;
        Ok([
            catalogue.read(artifacts[0]).await?,
            catalogue.read(artifacts[1]).await?,
        ])
    }

    pub async fn desktop_version() -> Option<Version> {
        match Catalogue::load().await.ok()? {
            Catalogue::Release(release) => release.desktop,
            Catalogue::Checksums(_) => None,
        }
    }

    pub async fn load(target: Target) -> Result<Self, String> {
        Ok(Self {
            target,
            catalogue: Catalogue::load().await?,
        })
    }

    pub fn versions(&self) -> Result<Option<Versions>, String> {
        let Catalogue::Release(release) = &self.catalogue else {
            return Ok(None);
        };
        let version = |id| release.image(id).map(|image| image.version.clone());
        Ok(Some(Versions {
            controller: version(self.target.firmware.artifact)?,
            scanner: self
                .target
                .profile
                .scanner_artifact
                .map(version)
                .transpose()?,
        }))
    }

    pub async fn controller_bytes(&self) -> Result<Vec<u8>, String> {
        self.catalogue.read(self.target.firmware.artifact).await
    }

    /// The firmware for both halves.
    pub async fn scanner_bytes(&self) -> Result<Vec<u8>, String> {
        let id = self
            .target
            .profile
            .scanner_artifact
            .ok_or("This keyboard has no separate firmware for its halves.")?;
        self.catalogue.read(id).await
    }

    pub async fn download<P: Validate>(&self) -> Result<Bundle<P>, String> {
        let controller = self.controller_bytes().await?;
        let scanner = match self.target.profile.scanner_artifact {
            Some(id) => Some(self.catalogue.read(id).await?),
            None => None,
        };
        Bundle::assemble(self.target, controller, scanner, false)
    }
}

impl<P: Validate> Bundle<P> {
    pub async fn download(target: Target) -> Result<Self, String> {
        Hosted::load(target).await?.download().await
    }
}

fn checksum<'a>(sums: &'a str, name: &str) -> Result<&'a str, String> {
    let mut matches = sums.lines().filter_map(|line| {
        let (hex, file) = line.split_once("  ")?;
        (file == name).then_some(hex)
    });
    let fail = || format!("Missing or invalid checksum for {name}.");
    let hex = matches.next().ok_or_else(fail)?;
    if matches.next().is_some() || hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(fail());
    }
    Ok(hex)
}

async fn download(path: &str) -> Result<Vec<u8>, String> {
    get(path)
        .await?
        .ok_or_else(|| format!("Missing firmware file {path}."))
}

#[cfg(not(feature = "hosted-firmware"))]
async fn get(_: &str) -> Result<Option<Vec<u8>>, String> {
    Err("Firmware downloads are unavailable in this build.".into())
}

#[cfg(feature = "hosted-firmware")]
const BASE: &str = if cfg!(all(target_arch = "wasm32", packaged_firmware)) {
    "/firmware"
} else {
    "https://keyhoarder.com/firmware"
};

#[cfg(all(feature = "hosted-firmware", not(target_arch = "wasm32")))]
async fn get(path: &str) -> Result<Option<Vec<u8>>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build()
        .into();
    let fail = || format!("Could not download {path}. Check your connection and retry.");
    let mut response = match agent.get(format!("{BASE}/{path}")).call() {
        Ok(response) if response.status() == 200 => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        _ => return Err(fail()),
    };
    response
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()
        .map(Some)
        .map_err(|_| fail())
}

#[cfg(all(feature = "hosted-firmware", target_arch = "wasm32"))]
async fn get(path: &str) -> Result<Option<Vec<u8>>, String> {
    use js_sys::{Array, Promise, Uint8Array};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::Response;

    let window = web_sys::window().ok_or("No browser window.")?;
    let fail = || format!("Could not download {path}. Check your connection and retry.");
    let timeout = crate::web::deadline(20_000);
    let fetch = window.fetch_with_str(&format!("{BASE}/{path}"));
    let response: Response = JsFuture::from(Promise::race(&Array::of2(&fetch, &timeout)))
        .await
        .map_err(|_| fail())?
        .unchecked_into();
    match response.status() {
        200 => (),
        404 => return Ok(None),
        _ => return Err(fail()),
    }
    let body = response.array_buffer().map_err(|_| fail())?;
    let bytes = JsFuture::from(Promise::race(&Array::of2(&body, &timeout)))
        .await
        .map_err(|_| fail())?;
    let bytes = Uint8Array::new(&bytes);
    if bytes.length() > 512 * 1024 {
        return Err(fail());
    }
    Ok(Some(bytes.to_vec()))
}

#[test]
fn controller_and_scanner_have_independent_release_versions() {
    let target = crate::targets()
        .find(|t| t.profile.scanner_artifact.is_some())
        .unwrap();
    let mut manifest = Manifest::current();
    manifest.version = Version::new(0, 1, 50);
    let image = |id, patch| firmware_manifest::Image {
        name: format!("{id}.bin"),
        version: Version::new(0, 1, patch),
        size: 1,
        sha256: digest(&[0]),
    };
    manifest
        .images
        .push(image(target.profile.scanner_artifact.unwrap(), 49));
    manifest.images.push(image(target.firmware.artifact, 43));
    let hosted = Hosted {
        target,
        catalogue: Catalogue::Release(manifest),
    };
    let versions = hosted.versions().unwrap().unwrap();
    assert_eq!(versions.controller, Version::new(0, 1, 43));
    assert_eq!(versions.scanner, Some(Version::new(0, 1, 49)));
    let legacy = Hosted {
        target,
        catalogue: Catalogue::Checksums(String::new()),
    };
    assert!(legacy.versions().unwrap().is_none());
}

#[test]
fn requires_one_exact_checksum_for_the_selected_file() {
    let sum = format!("{}  board.bin", "ab".repeat(32));
    assert_eq!(checksum(&sum, "board.bin").unwrap(), "ab".repeat(32));
    assert!(checksum(&sum, "other.bin").is_err());
    assert!(checksum(&format!("{sum}\n{sum}"), "board.bin").is_err());
    assert!(checksum(&sum.replace("ab", "gg"), "board.bin").is_err());
}
