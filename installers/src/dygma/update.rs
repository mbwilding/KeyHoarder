#[cfg(target_arch = "wasm32")]
pub use crate::dygma::web::{check_before_restart, supported};
pub use crate::dygma::{halves, stock::Failure};
use crate::{Hosted, Target, dygma, update::FirmwareStatus};
use std::collections::VecDeque;

#[derive(Clone)]
pub struct Versions {
    pub controller: semver::Version,
    pub scanner: Option<semver::Version>,
}

impl Versions {
    fn resolve(target: Target, versions: &firmware_bundle::Versions) -> Result<Self, String> {
        Ok(Self {
            controller: versions
                .get(target.firmware.artifact)
                .ok_or("Missing controller")?
                .clone(),
            scanner: target
                .firmware
                .artifacts()
                .nth(1)
                .and_then(|id| versions.get(id))
                .cloned(),
        })
    }
}

use crate::update::{Stage, Step};
use config_protocol::{LoaderStep, Maintenance, Request};
use dygma_neuron_loader::Image;
impl From<halves::Step> for Step {
    fn from(step: halves::Step) -> Self {
        match step {
            halves::Step::Checking => Self::Checking,
            halves::Step::Writing { done, total } => Self::Writing { done, total },
            halves::Step::Verifying => Self::Verifying,
            halves::Step::Current => Self::Current,
            halves::Step::Updated => Self::Updated,
        }
    }
}
impl From<dygma_neuron_loader::Stage> for Stage {
    fn from(stage: dygma_neuron_loader::Stage) -> Self {
        use dygma_neuron_loader::Stage::*;
        match stage {
            Loader => Self::Loader,
            Radio => Self::Compatibility,
            Erase => Self::Erase,
            Write => Self::Write,
            Verify => Self::Verify,
            Start => Self::Start,
        }
    }
}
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
    sides
        .unwrap_or_default()
        .map(crate::components::keyboard_version)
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
) -> Result<VecDeque<Firmware>, UpdateError> {
    let hosted = Hosted::load(target).await?;
    let versions = Versions::resolve(target, &hosted.versions()?.ok_or(UpdateError::Unverified)?)?;
    let plan = UpdatePlan::select(installed, scanners, &versions, only_halves)?;
    let neuron = if let Some(release) = plan.neuron {
        let image = dygma::check_neuron(target, &hosted.image(target.firmware.artifact).await?)?;
        Some(Firmware {
            name: release.to_string(),
            image: Payload::Controller(Arc::new(image)),
            release: Some(versions.clone()),
        })
    } else {
        None
    };
    let halves = if let Some(release) = plan.halves {
        let bytes = hosted
            .image(
                target
                    .firmware
                    .artifacts()
                    .nth(1)
                    .ok_or(UpdateError::Missing)?,
            )
            .await?;
        dygma::focus::validate(&bytes)?;
        Some(Firmware {
            name: release.to_string(),
            image: Payload::Halves(Arc::new(bytes)),
            release: Some(versions),
        })
    } else {
        None
    };
    Ok(neuron.into_iter().chain(halves).collect())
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
        mut progress: impl FnMut(crate::update::Flash),
    ) -> Result<(), Failure> {
        use crate::update::Flash;
        let controller = |stage: dygma_neuron_loader::Stage, done, total| {
            progress(Flash::Running {
                stage: stage.into(),
                done,
                total,
            })
        };
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Controller(image) => {
                dygma::native::run(target.loader(), image, controller).map_err(Failure::Stopped)
            }
            #[cfg(target_arch = "wasm32")]
            Self::Controller(image) => {
                dygma::web::update(target.loader(), automatic, image, controller).await
            }
            Self::Halves(image) => {
                let mut parts = [None; 2];
                for component in target.firmware.components {
                    if let keyboards::Report::Side(index) = component.part.report {
                        parts[index] = Some(component.part);
                    }
                }
                let [Some(left), Some(right)] = parts else {
                    return Err(Failure::Stopped("Missing component profile".into()));
                };
                halves::update(target, automatic, image, |side, step| {
                    progress(Flash::Component {
                        part: if side == halves::Side::Left {
                            left
                        } else {
                            right
                        },
                        step: step.into(),
                    })
                })
                .await
            }
        }
    }
}

fn shared_release(target: Target, versions: &firmware_bundle::Versions) -> Option<&Version> {
    versions.get(target.firmware.artifacts().nth(1)?)
}

pub(crate) fn review<'a>(
    target: Target,
    status: &'a FirmwareStatus,
    versions: &'a firmware_bundle::Versions,
    sides: Option<[config_protocol::Side; 2]>,
    simulated: bool,
) -> crate::update::Review<'a> {
    use crate::update::{Badge, Review};
    let shared = shared_release(target, versions);
    let group = shared.map(|v| halves_status(&scanner_versions(sides), v));
    let badge = match (status, group, shared) {
        (FirmwareStatus::Update(v), _, Some(_)) => Some(Badge::Primary(v)),
        (FirmwareStatus::Update(v), _, None) => Some(Badge::Available(v)),
        (FirmwareStatus::Current, Some(HalvesStatus::Older), Some(v)) => Some(Badge::Remaining(v)),
        (FirmwareStatus::Current, Some(HalvesStatus::Unknown), Some(v))
            if sides.is_some_and(|s| {
                s.iter()
                    .all(|side| side.link() == Some(config_protocol::Link::Cable))
            }) =>
        {
            Some(Badge::Check(v))
        }
        _ => None,
    };
    Review {
        badge,
        offer: offer(status, group, simulated),
    }
}
impl Firmware {
    pub fn refresh_needed(&self, target: Target, versions: &firmware_bundle::Versions) -> bool {
        self.image.requires_recheck()
            && self
                .release
                .as_ref()
                .is_some_and(|r| r.scanner.as_ref() != shared_release(target, versions))
    }
    pub fn expected(&self) -> Option<&Version> {
        self.release.as_ref().map(|r| &r.controller)
    }
    pub fn blocker(
        &self,
        target: Target,
        device: &config_client::Device,
        status: &FirmwareStatus,
        sides: Option<[config_protocol::Side; 2]>,
        versions: &firmware_bundle::Versions,
    ) -> Option<Blocker> {
        blocker(
            self,
            device,
            status,
            sides,
            shared_release(target, versions),
        )
    }
}

fn offer(
    status: &FirmwareStatus,
    group: Option<HalvesStatus>,
    simulated: bool,
) -> crate::update::Offer {
    use crate::update::{Action, Advice, Offer};
    let skip = matches!(group, Some(HalvesStatus::Current | HalvesStatus::Newer));
    let (action, advice) = match status {
        FirmwareStatus::Current if !skip => (
            Some(Action::Remaining),
            if group == Some(HalvesStatus::Older) {
                Advice::UpdateRemaining
            } else {
                Advice::CheckRemaining
            },
        ),
        FirmwareStatus::Update(_) => (
            Some(Action::All),
            if skip {
                Advice::UpdatePrimary
            } else {
                Advice::UpdateAll
            },
        ),
        FirmwareStatus::Checking => (None, Advice::Wait),
        _ => (
            (!simulated && *status != FirmwareStatus::Failed).then_some(Action::Retry),
            if *status == FirmwareStatus::Current {
                Advice::Current
            } else {
                Advice::Mismatch
            },
        ),
    };
    Offer { action, advice }
}
impl Payload {
    pub fn requires_recheck(&self) -> bool {
        matches!(self, Self::Halves(_))
    }
    pub fn alternate_key(&self, sides: Option<[config_protocol::Side; 2]>) -> bool {
        self.requires_recheck() && sides.is_some_and(|s| !s[0].connected && s[1].connected)
    }
}

pub fn result(completed: &std::collections::BTreeMap<&str, Step>) -> crate::update::Summary {
    use crate::update::Summary;
    use Step::{Current, Updated};
    match (completed.get("left"), completed.get("right")) {
        (Some(Current), Some(Current)) => Summary::Matched,
        (Some(Current), Some(Updated)) => Summary::Right,
        (Some(Updated), Some(Current)) => Summary::Left,
        (Some(Updated), Some(Updated)) => Summary::Both,
        _ => Summary::Updated,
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
