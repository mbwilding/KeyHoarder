#[cfg(target_arch = "wasm32")]
pub use crate::dygma::web::{check_before_restart, supported};
pub use crate::dygma::{halves, stock::Failure};
use crate::{Hosted, Target, Versions, dygma};
use config_protocol::{LoaderStep, Maintenance, Request};
use dygma_neuron_loader::Image;
pub use dygma_neuron_loader::Stage;
use semver::Version;
use std::sync::Arc;

#[derive(Clone)]
pub struct Firmware {
    pub name: String,
    pub image: Payload,
    pub release: Option<Versions>,
}

#[derive(Clone)]
pub enum Payload {
    Controller(Arc<Image>),
    Halves(Arc<Vec<u8>>),
}

impl Payload {
    pub fn request(&self, step: LoaderStep) -> Request<'static> {
        match self {
            Self::Controller(_) => Request::Loader(step),
            Self::Halves(_) => Request::Maintenance(Maintenance::UpdateHalves(step)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Flash {
    #[default]
    Idle,
    Downloading,
    CheckingController,
    /// Awaiting confirmation before sending the image.
    Confirm,
    /// Armed and waiting for the top left key.
    Key,
    /// The keyboard is restarting into its loader.
    Entering,
    /// Waiting for the browser's serial port chooser.
    Port {
        error: Option<String>,
    },
    Running {
        stage: Stage,
        done: usize,
        total: usize,
    },
    Halves {
        side: halves::Side,
        step: halves::Step,
    },
    /// Installed and started; waiting for the keyboard to come back.
    Restarting,
    Done,
    Failed(String),
}

impl Flash {
    /// Whether an update is under way and the page should not be left to chance.
    pub fn busy(&self) -> bool {
        !matches!(
            self,
            Self::Idle | Self::Confirm | Self::Done | Self::Failed(_)
        )
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum FirmwareStatus {
    #[default]
    Unavailable,
    Checking,
    Current,
    Update(Version),
    Newer(Version),
    Unknown(Version),
    Failed,
}

impl FirmwareStatus {
    pub fn compare(installed: &str, hosted: Version) -> Self {
        let Ok(installed) = Version::parse(installed) else {
            return Self::Unknown(hosted);
        };
        match installed.cmp_precedence(&hosted) {
            std::cmp::Ordering::Less => Self::Update(hosted),
            std::cmp::Ordering::Equal if installed == hosted => Self::Current,
            std::cmp::Ordering::Equal => Self::Unknown(hosted),
            std::cmp::Ordering::Greater => Self::Newer(hosted),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HalvesStatus {
    Unknown,
    Older,
    Current,
    Newer,
}

pub fn halves_status(installed: &[Option<Version>; 2], release: &Version) -> HalvesStatus {
    let mut known = installed
        .iter()
        .flatten()
        .map(|v| v.cmp_precedence(release));
    if known.clone().any(|order| order.is_gt()) {
        HalvesStatus::Newer
    } else if known.any(|order| order.is_lt()) {
        HalvesStatus::Older
    } else if installed.contains(&None) {
        HalvesStatus::Unknown
    } else {
        HalvesStatus::Current
    }
}

pub fn scanner_versions(sides: Option<[config_protocol::Side; 2]>) -> [Option<Version>; 2] {
    sides.unwrap_or_default().map(|side| {
        if side.link() != Some(config_protocol::Link::Cable) {
            return None;
        }
        let [major, minor, patch] = keyboards::component_parts(side.version?)?;
        Some(Version::new(major, minor, patch))
    })
}

#[derive(Debug)]
pub enum UpdateError {
    Version(Version),
    Missing,
    Newer,
    Unverified,
    Validation(String),
}
impl From<String> for UpdateError {
    fn from(error: String) -> Self {
        Self::Validation(error)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct UpdatePlan {
    neuron: Option<Version>,
    halves: Option<Version>,
}

impl UpdatePlan {
    fn select(
        installed: &str,
        scanners: &[Option<Version>; 2],
        versions: &Versions,
        only_halves: bool,
    ) -> Result<Self, UpdateError> {
        let neuron = match FirmwareStatus::compare(installed, versions.controller.clone()) {
            FirmwareStatus::Current => None,
            FirmwareStatus::Update(version) if !only_halves => Some(version),
            _ => {
                return Err(UpdateError::Version(versions.controller.clone()));
            }
        };
        let release = versions.scanner.clone().ok_or(UpdateError::Missing)?;
        let halves = match halves_status(scanners, &release) {
            HalvesStatus::Newer if neuron.is_none() => {
                return Err(UpdateError::Newer);
            }
            HalvesStatus::Newer | HalvesStatus::Current => None,
            HalvesStatus::Older | HalvesStatus::Unknown => Some(release),
        };
        Ok(Self { neuron, halves })
    }
}

pub async fn prepare_update(
    target: Target,
    installed: &str,
    scanners: &[Option<Version>; 2],
    only_halves: bool,
) -> Result<(Option<Firmware>, Option<Firmware>), UpdateError> {
    let hosted = Hosted::load(target).await?;
    let versions = hosted.versions()?.ok_or(UpdateError::Unverified)?;
    let plan = UpdatePlan::select(installed, scanners, &versions, only_halves)?;
    let neuron = if let Some(release) = plan.neuron {
        let image = dygma::check_neuron(target, &hosted.controller_bytes().await?)?;
        Some(Firmware {
            name: release.to_string(),
            image: Payload::Controller(Arc::new(image)),
            release: Some(versions.clone()),
        })
    } else {
        None
    };
    let halves = if let Some(release) = plan.halves {
        let bytes = hosted.scanner_bytes().await?;
        dygma::focus::validate(&bytes)?;
        Some(Firmware {
            name: release.to_string(),
            image: Payload::Halves(Arc::new(bytes)),
            release: Some(versions),
        })
    } else {
        None
    };
    Ok((neuron, halves))
}

pub enum Blocker {
    ControllerCurrent,
    CheckingVersion,
    ControllerFirst,
    IncompatibleController,
    CableRequired,
    ReleaseChanged,
    ScannersCurrent,
    NewerScanner,
}

pub fn blocker(
    file: &Firmware,
    device: &config_client::Device,
    status: &FirmwareStatus,
    sides: Option<[config_protocol::Side; 2]>,
    scanner: Option<&Version>,
) -> Option<Blocker> {
    if matches!(file.image, Payload::Controller(_)) {
        let release = file.release.as_ref()?;
        return (!matches!(
            FirmwareStatus::compare(&device.version, release.controller.clone()),
            FirmwareStatus::Update(_)
        ))
        .then_some(Blocker::ControllerCurrent);
    }
    match status {
        FirmwareStatus::Current => (),
        FirmwareStatus::Checking => {
            return Some(Blocker::CheckingVersion);
        }
        FirmwareStatus::Update(_) => {
            return Some(Blocker::ControllerFirst);
        }
        _ => {
            return Some(Blocker::IncompatibleController);
        }
    }
    if sides.is_some_and(|sides| {
        sides.iter().any(|side| {
            matches!(
                side.link(),
                Some(config_protocol::Link::Radio | config_protocol::Link::Bluetooth)
            )
        })
    }) {
        return Some(Blocker::CableRequired);
    }
    let release = file.release.as_ref()?;
    if device.version != release.controller.to_string() || scanner.cloned() != release.scanner {
        return Some(Blocker::ReleaseChanged);
    }
    match scanner.map(|release| halves_status(&scanner_versions(sides), release)) {
        Some(HalvesStatus::Current) => Some(Blocker::ScannersCurrent),
        Some(HalvesStatus::Newer) => Some(Blocker::NewerScanner),
        _ => None,
    }
}

impl Payload {
    pub fn validate(bytes: Vec<u8>, target: Option<Target>) -> Result<Self, String> {
        if halves::is_image(&bytes) {
            return Ok(Self::Halves(Arc::new(bytes)));
        }
        let image = match target {
            Some(target) => dygma::check_neuron(target, &bytes)?,
            None => Image::from_bin(&bytes).map_err(|fault| fault.text().to_owned())?,
        };
        Ok(Self::Controller(Arc::new(image)))
    }
    pub fn simulate(&self) -> Result<(), String> {
        match self {
            Self::Controller(image) => dygma::simulate(image, |_, _, _| {}),
            Self::Halves(_) => Ok(()),
        }
    }
    pub async fn install(
        &self,
        target: Target,
        automatic: bool,
        controller: impl FnMut(Stage, usize, usize),
        scanners: impl FnMut(halves::Side, halves::Step),
    ) -> Result<(), Failure> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Controller(image) => {
                dygma::native::run(target.loader(), image, controller).map_err(Failure::Stopped)
            }
            #[cfg(target_arch = "wasm32")]
            Self::Controller(image) => {
                dygma::web::update(target.loader(), automatic, image, controller).await
            }
            Self::Halves(image) => halves::update(target, automatic, image, scanners).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_only_the_components_that_need_an_update_or_a_check() {
        let v = |patch| Version::new(0, 1, patch);
        let select = |running, sides: [Option<u64>; 2], only_halves| {
            UpdatePlan::select(
                running,
                &sides.map(|side| side.map(v)),
                &Versions {
                    controller: v(43),
                    scanner: Some(v(49)),
                },
                only_halves,
            )
        };
        let current = [Some(49); 2];
        let mixed = [Some(48), Some(49)];
        for (running, sides, only, neuron, halves) in [
            ("0.1.43", [None; 2], false, None, Some(49)),
            ("0.1.43", mixed, false, None, Some(49)),
            ("0.1.43", [Some(49), None], false, None, Some(49)),
            ("0.1.43", current, false, None, None),
            ("0.1.43", mixed, true, None, Some(49)),
            ("0.1.42", current, false, Some(43), None),
            ("0.1.42", [Some(50); 2], false, Some(43), None),
            ("0.1.42", mixed, false, Some(43), Some(49)),
        ] {
            assert_eq!(
                select(running, sides, only).unwrap(),
                UpdatePlan {
                    neuron: neuron.map(v),
                    halves: halves.map(v),
                }
            );
        }
        assert!(select("0.1.42", mixed, true).is_err());
        for only in [false, true] {
            for installed in ["custom", "0.1.43+local", "0.1.50"] {
                assert!(select(installed, mixed, only).is_err());
            }
            assert!(select("0.1.43", [Some(47), Some(50)], only).is_err());
        }
    }
}
