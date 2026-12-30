pub use crate::dygma::update::{Blocker, Failure, Firmware, Payload, UpdateError};
use crate::{Target, components::Versions, workflow::plan};
use config_protocol::Side;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Live {
    Focus,
}

impl Live {
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Focus => &["bin"],
        }
    }
}

pub fn local(
    target: Target,
    simulated: bool,
    name: String,
    bytes: Vec<u8>,
) -> Result<Firmware, String> {
    if !crate::workflow::compatible(target) {
        return Err("Incompatible firmware target.".into());
    }
    let image = match plan(target).live_update {
        Some(Live::Focus) => Payload::validate(bytes, (!simulated).then_some(target))?,
        None => return Err("This keyboard does not support live updates.".into()),
    };
    Ok(Firmware {
        name,
        image,
        release: None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Checking,
    Writing { done: usize, total: usize },
    Verifying,
    Current,
    Updated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Loader,
    Compatibility,
    Erase,
    Write,
    Verify,
    Start,
}

#[cfg(target_arch = "wasm32")]
pub use crate::dygma::update::{check_before_restart, supported};
use semver::Version;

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
    Component {
        part: &'static keyboards::Part,
        step: Step,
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
pub enum Action {
    All,
    Remaining,
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advice {
    UpdatePrimary,
    UpdateAll,
    UpdateRemaining,
    CheckRemaining,
    Wait,
    Current,
    Mismatch,
}

pub struct Offer {
    pub action: Option<Action>,
    pub advice: Advice,
}

pub async fn prepare_update(
    target: crate::Target,
    installed: &str,
    sides: Option<[config_protocol::Side; 2]>,
    action: Action,
) -> Result<std::collections::VecDeque<Firmware>, UpdateError> {
    if action == Action::Retry || !crate::workflow::compatible(target) {
        return Err(UpdateError::Unverified);
    }
    match plan(target).live_update.ok_or(UpdateError::Unverified)? {
        Live::Focus => {
            crate::dygma::update::prepare_update(
                target,
                installed,
                &crate::dygma::update::scanner_versions(sides),
                action == Action::Remaining,
            )
            .await
        }
    }
}

pub fn reports_changed(
    target: Target,
    before: Option<[Side; 2]>,
    after: Option<[Side; 2]>,
) -> bool {
    match plan(target).live_update {
        Some(Live::Focus) => {
            crate::dygma::update::scanner_versions(before)
                != crate::dygma::update::scanner_versions(after)
        }
        None => before != after,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Badge<'a> {
    Available(&'a Version),
    Primary(&'a Version),
    Remaining(&'a Version),
    Check(&'a Version),
}

pub struct Review<'a> {
    pub offer: Offer,
    pub badge: Option<Badge<'a>>,
}

pub fn review<'a>(
    target: Option<Target>,
    status: &'a FirmwareStatus,
    versions: &'a Versions,
    sides: Option<[Side; 2]>,
    simulated: bool,
) -> Review<'a> {
    if let Some(t) = target
        && let Some(live) = plan(t).live_update
    {
        return match live {
            Live::Focus => crate::dygma::update::review(t, status, versions, sides, simulated),
        };
    }
    Review {
        offer: Offer {
            action: None,
            advice: Advice::Current,
        },
        badge: if let FirmwareStatus::Update(v) = status {
            Some(Badge::Available(v))
        } else {
            None
        },
    }
}

pub enum Summary {
    Matched,
    Left,
    Right,
    Both,
    Updated,
}

#[derive(Default)]
pub struct Progress(std::collections::BTreeMap<&'static str, Step>);

impl Progress {
    pub fn step(&self, id: &str) -> Option<Step> {
        self.0.get(id).copied()
    }
    pub fn record(&mut self, event: &Flash) {
        if let Flash::Component { part, step } = event {
            self.0.insert(part.id, *step);
        }
    }
    pub fn summary(&self, target: Option<Target>) -> Summary {
        match target.and_then(|t| plan(t).live_update) {
            Some(Live::Focus) => crate::dygma::update::result(&self.0),
            None => Summary::Updated,
        }
    }
}
