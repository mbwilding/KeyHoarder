mod guide;
pub use guide::{Item, Prompt, guide};
#[cfg(target_arch = "wasm32")]
pub fn supported(target: Target, hid: bool) -> bool {
    if plan(target).inspect {
        dfu::web::supported()
    } else {
        hid && crate::update::supported()
    }
}
#[cfg(not(target_arch = "wasm32"))]
use crate::dfu::native as usb;
#[cfg(target_arch = "wasm32")]
use crate::dfu::web as usb;
pub use crate::dygma::Step;
use crate::{
    Driver, Package, Payload, Target, dfu,
    dygma::{
        self,
        stock::{self, Failure},
    },
    restore::{Pending, Phase},
    uf2,
};
use std::sync::Arc;

#[derive(Default)]
pub enum Stage {
    #[default]
    Start,
    Source(Option<String>),
    Fetching,
    Progress(Step),
    Loader(Option<String>),
    Programming,
    Reconnecting,
    Restoring,
    Reconnect(Option<String>),
    Stopped(String),
    Recovery(String),
    Dfu(dfu::Step, usize, usize),
    Confirm(Arc<dfu::Inspection>),
    Done(Option<String>),
}

impl From<Failure> for Stage {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Permission => Self::Loader(None),
            Failure::Stopped(e) => Self::Stopped(e),
            Failure::RetryChooser(e) => Self::Loader(Some(e)),
            Failure::Recovery(e) => Self::Recovery(e),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Method {
    Package(Target),
    Paired(&'static keyboards::Keyboard),
}

pub fn methods(board: &'static keyboards::Keyboard) -> impl Iterator<Item = Method> {
    board
        .firmware
        .iter()
        .filter_map(move |firmware| {
            let target = Target {
                keyboard: board,
                firmware,
                profile: firmware.first_install?,
            };
            compatible(target).then_some(target)
        })
        .map(Method::Package)
        .chain(uf2::halves(board).map(|_| Method::Paired(board)))
}

fn compatible(t: Target) -> bool {
    match t.profile.driver {
        Driver::FocusN2 => dygma_device::defy::supports_install(t.keyboard, t.firmware),
        Driver::FocusUf2 => dygma::uf2::compatible(t),
        Driver::Stm32Dfu => dfu::Layout::for_target(t).is_ok(),
    }
}

#[derive(Clone, Copy)]
pub enum Output {
    Application,
    Paired,
    Manual { scanner: &'static str },
    Sealed { scanner: &'static str },
}

pub fn output(
    keyboard: &'static keyboards::Keyboard,
    firmware: &'static keyboards::Firmware,
) -> Result<Option<Output>, String> {
    if firmware.paired_uf2() {
        return Ok(Some(Output::Paired));
    }
    let Some(profile) = firmware.first_install else {
        return Ok(None);
    };
    let target = Target {
        keyboard,
        firmware,
        profile,
    };
    if !compatible(target) {
        return Err(format!(
            "Unsupported installation target {}/{}",
            keyboard.vendor, keyboard.model
        ));
    }
    let scanner = || profile.scanner_artifact.ok_or("Missing scanner profile");
    Ok(Some(match profile.driver {
        Driver::Stm32Dfu => Output::Application,
        Driver::FocusUf2 => Output::Manual {
            scanner: scanner()?,
        },
        Driver::FocusN2 => Output::Sealed {
            scanner: scanner()?,
        },
    }))
}

pub fn verify_paired(bytes: Vec<u8>, artifact: &str) -> Result<Vec<u8>, String> {
    uf2::Image::check(bytes, artifact)
        .map(|i| i.bytes().to_vec())
        .ok_or_else(|| format!("Invalid UF2 for {artifact}"))
}

impl Method {
    pub fn description(self) -> &'static str {
        match self {
            Self::Package(target) => target.profile.description,
            Self::Paired(_) => "nice!nano v2 · S140 6.1.1 · UF2",
        }
    }

    pub fn id(self) -> String {
        match self {
            Self::Package(t) => t.firmware.artifact.into(),
            Self::Paired(b) => format!("{}-{}", b.vendor, b.model),
        }
    }

    pub fn components(self) -> Vec<&'static str> {
        match self {
            Self::Package(t) => std::iter::once(t.firmware.artifact)
                .chain(t.profile.scanner_artifact)
                .collect(),
            Self::Paired(b) => b.firmware.iter().map(|f| f.artifact).collect(),
        }
    }
}

pub fn import_backup(target: Target, bytes: &[u8]) -> Result<keyboard_settings::Model, String> {
    if !plan(target).live_update {
        return Err("Unsupported backup format".into());
    }
    dygma::Backup::parse(target, bytes).map(|b| b.model)
}

pub fn connected(device: &config_client::Device, simulated: bool) -> Option<Target> {
    let board = keyboards::find(&device.vendor, &device.model)?;
    crate::targets().find(|t| {
        t.keyboard == board && (simulated || t.firmware.board == device.board) && compatible(*t)
    })
}

#[derive(Clone, Copy)]
pub enum Instruction {
    Read,
    Scanners,
    Controller,
    Restore,
    Save,
    Copy,
    Check,
    Install,
    Connect,
}

pub struct Plan {
    pub steps: &'static [Instruction],
    pub inspect: bool,
    pub manual_copy: bool,
    pub live_update: bool,
}

impl Plan {
    pub fn extension(&self, scanner: bool) -> &'static str {
        if self.manual_copy && !scanner {
            "uf2"
        } else {
            "bin"
        }
    }
}

pub fn plan(target: Target) -> Plan {
    use Instruction::*;
    let driver = target.profile.driver;
    Plan {
        steps: match driver {
            Driver::FocusN2 => &[Read, Scanners, Controller, Restore],
            Driver::FocusUf2 => &[Save, Scanners, Copy],
            Driver::Stm32Dfu => &[Check, Install, Connect],
        },
        inspect: driver == Driver::Stm32Dfu,
        manual_copy: driver == Driver::FocusUf2,
        live_update: driver == Driver::FocusN2,
    }
}

pub const MANUAL_GUIDE: &str = "https://github.com/mbwilding/KeyHoarder/blob/main/docs/devices/dygma/defy.md#wired-neuron-installation-and-updates";

pub fn encode_uf2(firmware: &keyboards::Firmware, bytes: &[u8]) -> Result<Vec<u8>, String> {
    match firmware.controller.loader() {
        keyboards::Loader::NiceNanoUf2 => uf2::nice_nano(bytes, firmware.artifact),
        keyboards::Loader::FocusUf2 => dygma::uf2::rp2040(bytes),
        _ => Err("The selected controller does not use UF2".into()),
    }
}

pub fn manual_image(package: &Package, target: Target) -> Option<&Vec<u8>> {
    match package.payload(target).ok()? {
        Payload::Wired { uf2, .. } => Some(uf2),
        _ => None,
    }
}

pub fn part(
    target: Target,
    controller: &mut Option<Vec<u8>>,
    bytes: Vec<u8>,
) -> Result<Option<Package>, String> {
    if let Some(main) = controller {
        return Package::from_files(target, main.clone(), Some(bytes)).map(Some);
    }
    if target.profile.scanner_artifact.is_none() {
        return Package::from_files(target, bytes, None).map(Some);
    }
    match target.profile.driver {
        Driver::FocusUf2 => dygma::uf2::validate(target, &bytes)?,
        Driver::FocusN2 => {
            dygma::check_neuron(target, &bytes)?;
        }
        _ => return Err("Unsupported scanner".into()),
    }
    *controller = Some(bytes);
    Ok(None)
}

impl Stage {
    pub fn needs_acknowledgement(&self, target: Option<Target>) -> bool {
        match self {
            Self::Confirm(data) => !data.is_update(),
            Self::Start | Self::Stopped(_) => target.is_some_and(|t| !plan(t).inspect),
            Self::Loader(_) => true,
            _ => false,
        }
    }

    pub fn advance(&self) -> bool {
        matches!(self, Self::Loader(None))
    }

    pub fn active(&self) -> Option<usize> {
        Some(match self {
            Self::Progress(Step::Key | Step::Writing(..) | Step::CheckingHalves)
            | Self::Confirm(_) => 1,
            Self::Dfu(step, ..) if *step != dfu::Step::Identify => 1,
            Self::Progress(Step::Restart) | Self::Loader(_) | Self::Programming | Self::Done(_) => {
                2
            }
            Self::Reconnect(_) | Self::Reconnecting | Self::Restoring => 3,
            Self::Recovery(_) => return None,
            _ => 0,
        })
    }
}

pub enum Progress {
    Stage(Stage),
    Write(dygma_neuron_loader::Stage, usize, usize),
}
pub enum Outcome {
    Stage(Stage),
    Restore(Box<Pending>),
}

pub struct Task {
    package: Arc<Package>,
    target: Target,
    action: Action,
}

enum Action {
    Scanners,
    Manual,
    Inspect,
    Program(Arc<dfu::Inspection>),
    Controller(Box<Pending>, bool),
}

#[derive(Debug)]
pub struct MissingCheckpoint;

impl Task {
    pub fn start(
        stage: &Stage,
        package: Arc<Package>,
        target: Target,
        saved: bool,
        read: impl FnOnce() -> Option<Pending>,
        automatic: bool,
    ) -> Result<Option<Self>, MissingCheckpoint> {
        if package.target() != target {
            return Err(MissingCheckpoint);
        }
        let action = match stage {
            Stage::Start | Stage::Stopped(_) => match target.profile.driver {
                Driver::FocusUf2 if !saved => return Ok(None),
                Driver::FocusUf2 => Action::Manual,
                Driver::Stm32Dfu => Action::Inspect,
                Driver::FocusN2 => Action::Scanners,
            },
            Stage::Confirm(data) if plan(target).inspect => Action::Program(data.clone()),
            Stage::Loader(_) if plan(target).live_update => {
                let pending = read()
                    .filter(|p| {
                        p.target() == Some(target)
                            && p.phase == Phase::Loader
                            && p.matches(&package)
                    })
                    .ok_or(MissingCheckpoint)?;
                Action::Controller(Box::new(pending), automatic)
            }
            _ => return Ok(None),
        };
        Ok(Some(Self {
            package,
            target,
            action,
        }))
    }

    pub fn initial(&self) -> Stage {
        match self.action {
            Action::Inspect => Stage::Dfu(dfu::Step::Identify, 0, 0),
            Action::Program(_) => Stage::Dfu(dfu::Step::Compare, 0, 0),
            Action::Scanners | Action::Manual => Stage::Progress(Step::Checking),
            Action::Controller(..) => Stage::Programming,
        }
    }

    pub async fn execute(
        self,
        checkpoint: impl Fn(&Pending) -> Result<(), String>,
        mut show: impl FnMut(Progress),
    ) -> Outcome {
        let Self {
            package,
            target,
            action,
        } = self;
        let step = |s| show(Progress::Stage(Stage::Progress(s)));
        Outcome::Stage(match action {
            Action::Manual => match package.payload(target) {
                Ok(Payload::Wired { scanner, .. }) => stock::wired(target, scanner, step)
                    .await
                    .map(Stage::Done)
                    .unwrap_or_else(Stage::from),
                _ => Stage::Stopped("Choose the matching controller and scanner files.".into()),
            },
            Action::Inspect => match usb::inspect(target, |s, n, total| {
                show(Progress::Stage(Stage::Dfu(s, n, total)))
            })
            .await
            {
                Ok(data) => Stage::Confirm(Arc::new(data)),
                Err(why) => Stage::Stopped(why),
            },
            Action::Program(data) => match usb::install(&package, &data, |s, n, total| {
                show(Progress::Stage(Stage::Dfu(s, n, total)))
            })
            .await
            {
                Ok(()) => Stage::Done(None),
                Err(why) => Stage::Recovery(why),
            },
            Action::Scanners => stock::scanners(&package, target, step, checkpoint)
                .await
                .map(Stage::Loader)
                .unwrap_or_else(Stage::from),
            Action::Controller(mut pending, automatic) => {
                match stock::controller(
                    automatic,
                    &package,
                    &mut pending,
                    |s, n, total| show(Progress::Write(s, n, total)),
                    checkpoint,
                )
                .await
                {
                    Ok(()) => return Outcome::Restore(pending),
                    Err(why) => why.into(),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_published_component_has_one_installation_method() {
        let mut expected: Vec<_> = keyboards::install_artifacts().collect();
        let mut actual: Vec<_> = keyboards::ALL
            .iter()
            .flat_map(methods)
            .flat_map(Method::components)
            .collect();
        expected.sort();
        actual.sort();
        assert_eq!(expected, actual);
    }

    #[test]
    fn first_install_keeps_confirmation_and_recovery_separate() {
        for t in crate::targets() {
            let start = guide(t, &Stage::Start, false);
            assert!(!start.is_empty());
            assert_eq!(
                start.iter().any(|item| matches!(item, Item::Risk)),
                Stage::Start.needs_acknowledgement(Some(t))
            );
            let recovery = Stage::Recovery("interrupted".into());
            let items = guide(t, &recovery, false);
            assert!(
                items
                    .iter()
                    .any(|item| matches!(item, Item::Alert(_, "interrupted")))
            );
            assert!(
                !items
                    .iter()
                    .any(|item| matches!(item, Item::Continue(_) | Item::Save | Item::Copy))
            );
            assert!(!recovery.advance());
        }
    }
}
