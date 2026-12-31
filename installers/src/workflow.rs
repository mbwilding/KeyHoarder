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
pub use crate::dygma::Step;
use crate::{Driver, Package, Payload, Target, dfu, dygma, restore::Pending, uf2};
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

pub(crate) fn compatible(t: Target) -> bool {
    match t.profile.driver {
        Driver::FocusN2 => dygma_device::defy::supports_install(t.keyboard, t.firmware),
        Driver::FocusUf2 => dygma::uf2::compatible(t),
        Driver::Stm32Dfu => dfu::Layout::for_target(t).is_ok(),
    }
}

pub fn outputs(
    keyboard: &'static keyboards::Keyboard,
    firmware: &'static keyboards::Firmware,
) -> Result<impl Iterator<Item = &'static keyboards::Component>, String> {
    if let Some(profile) = firmware.first_install
        && !compatible(Target {
            keyboard,
            firmware,
            profile,
        })
    {
        return Err(format!(
            "Unsupported installation target {}/{}",
            keyboard.vendor, keyboard.model
        ));
    }
    let publish = firmware.first_install.is_some() || firmware.paired_uf2();
    Ok(firmware.images().filter(move |_| publish))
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

    fn firmware(self) -> &'static [keyboards::Firmware] {
        match self {
            Self::Package(t) => std::slice::from_ref(t.firmware),
            Self::Paired(b) => b.firmware,
        }
    }
    pub fn components(self) -> impl Iterator<Item = &'static keyboards::Component> {
        self.firmware().iter().flat_map(|f| f.components)
    }
    pub fn artifacts(self) -> Vec<&'static str> {
        self.firmware()
            .iter()
            .flat_map(keyboards::Firmware::artifacts)
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Import {
    Bazecor,
}
impl Import {
    pub fn recognise(bytes: &[u8]) -> Option<Self> {
        (bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')).then_some(Self::Bazecor)
    }
    pub fn decode(self, target: Target, bytes: &[u8]) -> Result<keyboard_settings::Model, String> {
        if !compatible(target) || !plan(target).imports.contains(&self) {
            return Err("Unsupported backup format".into());
        }
        match self {
            Self::Bazecor => dygma::Backup::parse(target, bytes).map(|b| b.model),
        }
    }
}
pub fn backup_extensions(target: Option<Target>) -> Vec<&'static str> {
    let mut extensions = vec!["toml"];
    if let Some(t) = target.filter(|t| compatible(*t)) {
        extensions.extend(plan(t).imports.iter().map(|format| match format {
            Import::Bazecor => "json",
        }));
    }
    extensions
}

pub fn release(device: &config_client::Device) -> Option<(Method, &'static str)> {
    let board = keyboards::find(&device.vendor, &device.model)?;
    methods(board).find_map(|method| {
        let installed = method.firmware().iter().find(|f| f.board == device.board)?;
        Some((method, installed.artifact))
    })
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilePrompt {
    Standard,
    Controller,
    ControllerUf2,
    Shared,
}

#[derive(Clone, Copy)]
pub struct Manual {
    pub url: &'static str,
    pub title: Prompt,
    pub instructions: Prompt,
    pub warning: Prompt,
}

pub struct Plan {
    pub steps: &'static [Instruction],
    pub inspect: bool,
    pub manual: Option<Manual>,
    pub live_update: Option<crate::update::Live>,
    pub restore: bool,
    pub imports: &'static [Import],
    pub files: &'static [FilePrompt],
}

impl FilePrompt {
    pub fn extension(self) -> &'static str {
        match self {
            Self::ControllerUf2 => "uf2",
            _ => "bin",
        }
    }
}

pub fn plan(target: Target) -> Plan {
    match target.profile.driver {
        Driver::FocusN2 => dygma::wireless(),
        Driver::FocusUf2 => dygma::wired(),
        Driver::Stm32Dfu => dfu::plan(),
    }
}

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

#[derive(Default)]
pub struct Files(Vec<Vec<u8>>);

impl Files {
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn prompt(&self, target: Target) -> Option<FilePrompt> {
        plan(target).files.get(self.index()).copied()
    }

    pub fn index(&self) -> usize {
        self.0.len()
    }
    pub fn accept(&mut self, target: Target, bytes: Vec<u8>) -> Result<Option<Package>, String> {
        let n = target.firmware.artifacts().count();
        if self.index() + 1 < n {
            validate_part(target, self.index(), &bytes)?;
            self.0.push(bytes);
            return Ok(None);
        }
        let files = self.0.iter().cloned().chain([bytes]).collect();
        let package = Package::from_files(target, files)?;
        self.clear();
        Ok(Some(package))
    }
}
fn validate_part(target: Target, index: usize, bytes: &[u8]) -> Result<(), String> {
    match (target.profile.driver, index) {
        (Driver::FocusUf2, 0) => dygma::uf2::validate(target, bytes),
        (Driver::FocusN2, 0) => dygma::check_neuron(target, bytes).map(|_| ()),
        _ => Err("Unexpected firmware file.".into()),
    }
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
    Write(crate::update::Stage, usize, usize),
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
    Focus(dygma::install::Action),
    Dfu(dfu::install::Action),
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
        if package.target() != target || !compatible(target) {
            return Err(MissingCheckpoint);
        }
        let action = match target.profile.driver {
            Driver::FocusN2 | Driver::FocusUf2 => {
                dygma::install::Action::start(stage, &package, target, saved, read, automatic)?
                    .map(Action::Focus)
            }
            Driver::Stm32Dfu => dfu::install::Action::start(stage).map(Action::Dfu),
        };
        let Some(action) = action else {
            return Ok(None);
        };
        Ok(Some(Self {
            package,
            target,
            action,
        }))
    }

    pub fn initial(&self) -> Stage {
        match &self.action {
            Action::Focus(action) => action.initial(),
            Action::Dfu(action) => action.initial(),
        }
    }

    pub async fn execute(
        self,
        checkpoint: impl Fn(&Pending) -> Result<(), String>,
        show: impl FnMut(Progress),
    ) -> Outcome {
        let Self {
            package,
            target,
            action,
        } = self;
        match action {
            Action::Focus(action) => action.execute(&package, target, checkpoint, show).await,
            Action::Dfu(action) => action.execute(&package, target, show).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_counts_and_imports_are_independent_of_file_count() {
        assert_eq!(backup_extensions(None), ["toml"]);
        for (board, parts, images, import) in [
            (&keyboards::DYGMA_DEFY, 3, 2, true),
            (&keyboards::DYGMA_DEFY_WIRED, 3, 2, false),
            (&keyboards::FOOSTAN_CORNE_MINI_36, 2, 2, false),
            (&keyboards::ZSA_VOYAGER_CLASSIC, 1, 1, false),
            (&keyboards::ZSA_MOONLANDER, 1, 1, false),
        ] {
            let method = methods(board).next().unwrap();
            let ids: std::collections::BTreeSet<_> =
                method.components().map(|c| c.part.id).collect();
            assert_eq!(ids.len(), parts);
            assert_eq!(method.artifacts().len(), images);
            if let Method::Package(t) = method {
                assert_eq!(plan(t).files.len(), images);
                assert_eq!(backup_extensions(Some(t)).contains(&"json"), import);
                if !import {
                    assert!(Import::Bazecor.decode(t, b"{}").is_err());
                }
            }
        }
    }

    #[test]
    fn every_published_component_has_one_installation_method() {
        let mut expected: Vec<_> = keyboards::install_artifacts().collect();
        let mut actual: Vec<_> = keyboards::ALL
            .iter()
            .flat_map(methods)
            .flat_map(Method::artifacts)
            .collect();
        expected.sort();
        actual.sort();
        assert_eq!(expected, actual);
    }

    #[test]
    fn dygma_shows_the_windows_serial_message_without_adding_a_step() {
        let windows = |t, stage: &Stage| {
            guide(t, stage, true)
                .iter()
                .any(|i| matches!(i, Item::Windows(Prompt::WindowsSerial)))
        };
        let mut seen = [false; 2];
        for t in crate::targets() {
            match t.profile.driver {
                Driver::FocusN2 => {
                    assert!(windows(t, &Stage::Restoring) && !windows(t, &Stage::Reconnecting));
                    assert!(!Stage::Restoring.needs_acknowledgement(Some(t)));
                    assert!(!Stage::Restoring.advance());
                    seen[0] = true;
                }
                Driver::FocusUf2 => {
                    assert!(windows(t, &Stage::Done(None)));
                    seen[1] = true;
                }
                Driver::Stm32Dfu => {
                    for stage in [Stage::Start, Stage::Done(None)] {
                        assert!(!windows(t, &stage));
                    }
                }
            }
        }
        assert_eq!(seen, [true, true]);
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
