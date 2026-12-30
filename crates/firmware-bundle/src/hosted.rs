use super::{Bundle, Target, Validate};
use firmware_manifest::{Manifest, digest};
use semver::Version;

pub struct Hosted {
    target: Target,
    catalogue: Catalogue,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versions(pub std::collections::BTreeMap<&'static str, Version>);

impl Versions {
    pub async fn load(artifacts: Vec<&'static str>) -> Result<Option<Self>, String> {
        Self::from_catalogue(&Catalogue::load().await?, artifacts)
    }

    fn from_catalogue(
        catalogue: &Catalogue,
        artifacts: impl IntoIterator<Item = &'static str>,
    ) -> Result<Option<Self>, String> {
        let Catalogue::Release(release) = catalogue else {
            return Ok(None);
        };
        let mut versions = Self::default();
        for id in artifacts {
            versions.0.insert(id, release.image(id)?.version.clone());
        }
        Ok(Some(versions))
    }

    pub fn get(&self, artifact: &str) -> Option<&Version> {
        self.0.get(artifact)
    }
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
    pub async fn images<const N: usize>(artifacts: [&str; N]) -> Result<[Vec<u8>; N], String> {
        let catalogue = Catalogue::load().await?;
        let mut files = Vec::with_capacity(N);
        for id in artifacts {
            files.push(catalogue.read(id).await?);
        }
        Ok(files.try_into().expect("one image per artifact"))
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
        Versions::from_catalogue(&self.catalogue, self.target.firmware.artifacts())
    }

    pub async fn image(&self, id: &str) -> Result<Vec<u8>, String> {
        if !self.target.firmware.artifacts().any(|name| name == id) {
            return Err("Unexpected firmware component".into());
        }
        self.catalogue.read(id).await
    }

    pub async fn download<P: Validate>(&self) -> Result<Bundle<P>, String> {
        let mut files = Vec::new();
        for id in self.target.firmware.artifacts() {
            files.push(self.image(id).await?);
        }
        Bundle::assemble(self.target, files, false)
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
        .find(|t| t.firmware.artifacts().nth(1).is_some())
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
        .push(image(target.firmware.artifacts().nth(1).unwrap(), 49));
    manifest.images.push(image(target.firmware.artifact, 43));
    let hosted = Hosted {
        target,
        catalogue: Catalogue::Release(manifest),
    };
    let versions = hosted.versions().unwrap().unwrap();
    assert_eq!(
        versions.get(target.firmware.artifact),
        Some(&Version::new(0, 1, 43))
    );
    assert_eq!(
        versions.get(target.firmware.artifacts().nth(1).unwrap()),
        Some(&Version::new(0, 1, 49))
    );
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
