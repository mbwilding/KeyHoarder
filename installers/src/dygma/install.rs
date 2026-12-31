use super::{
    Step,
    stock::{self, Failure},
};
use crate::{
    Driver, Package, Payload, Target,
    restore::{Pending, Phase},
    workflow::{Item, MissingCheckpoint, Outcome, Progress, Prompt, Stage, plan},
};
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

pub(crate) enum Action {
    Scanners,
    Manual,
    Controller(Box<Pending>, bool),
}
impl Action {
    pub(crate) fn start(
        stage: &Stage,
        package: &Package,
        target: Target,
        saved: bool,
        read: impl FnOnce() -> Option<Pending>,
        automatic: bool,
    ) -> Result<Option<Self>, MissingCheckpoint> {
        Ok(Some(match stage {
            Stage::Start | Stage::Stopped(_) if target.profile.driver == Driver::FocusUf2 => {
                if !saved {
                    return Ok(None);
                }
                Action::Manual
            }
            Stage::Start | Stage::Stopped(_) => Action::Scanners,
            Stage::Loader(_) if plan(target).restore => {
                let pending = read()
                    .filter(|p| {
                        p.target() == Some(target) && p.phase == Phase::Loader && p.matches(package)
                    })
                    .ok_or(MissingCheckpoint)?;
                Action::Controller(Box::new(pending), automatic)
            }

            _ => return Ok(None),
        }))
    }
    pub(crate) fn initial(&self) -> Stage {
        match self {
            Action::Scanners | Action::Manual => Stage::Progress(Step::Checking),
            Action::Controller(..) => Stage::Programming,
        }
    }
    pub(crate) async fn execute(
        self,
        package: &Package,
        target: Target,
        checkpoint: impl Fn(&Pending) -> Result<(), String>,
        mut show: impl FnMut(Progress),
    ) -> Outcome {
        let step = |s| show(Progress::Stage(Stage::Progress(s)));
        Outcome::Stage(match self {
            Action::Manual => match package.payload(target) {
                Ok(Payload::Wired { scanner, .. }) => stock::wired(target, scanner, step)
                    .await
                    .map(Stage::Done)
                    .unwrap_or_else(Stage::from),
                _ => Stage::Stopped("Choose the matching controller and scanner files.".into()),
            },
            Action::Scanners => stock::scanners(package, target, step, checkpoint)
                .await
                .map(Stage::Loader)
                .unwrap_or_else(Stage::from),
            Action::Controller(mut pending, automatic) => {
                match stock::controller(
                    automatic,
                    package,
                    &mut pending,
                    |s, n, total| show(Progress::Write(s.into(), n, total)),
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

pub(crate) fn guide(target: Target, state: &Stage, saved: bool) -> Vec<Item<'_>> {
    use Item::*;
    use Prompt::*;
    let method = plan(target);
    let web = cfg!(target_arch = "wasm32");
    let mut body = Vec::new();
    if let Stage::Stopped(why) = state {
        body.push(Alert(Stopped, why));
    }
    match state {
        Stage::Start | Stage::Stopped(_) if method.manual.is_some() => {
            body.extend([Title(CableBoth), Note(KeepBackup), Link(super::MANUAL)]);
            if saved {
                body.extend([Caution(PrepareScanners), Risk, Continue(InstallScanners)])
            } else {
                body.extend([Note(SaveFirst), Risk, Save])
            }
        }
        Stage::Start | Stage::Stopped(_) => body.extend([
            Title(CableAndPower),
            Note(AutomaticBackup),
            Note(if web { StayInTab } else { StayInApp }),
            Risk,
            Continue(if matches!(state, Stage::Stopped(_)) {
                Retry
            } else {
                Start
            }),
        ]),
        Stage::Progress(step) => match step {
            Step::Checking => body.extend([
                Title(if web { ChooseDevice } else { Checking }),
                Note(ReleaseKeys),
            ]),
            Step::Reading => body.extend([Title(Reading), Note(ReleaseKeys)]),
            Step::Key => body.extend([Instructions, Caution(ConfirmKey)]),
            Step::CheckingHalves => body.push(Title(CheckingScanners)),
            Step::Writing(side, done, total) => body.push(Scanner(side, *done, *total)),
            Step::Restart => body.push(Title(if method.manual.is_some() {
                ScannersVerified
            } else {
                RestartingController
            })),
        },
        Stage::Loader(error) => body.extend([
            match error {
                Some(why) => Alert(ControllerFailed, why),
                None => Title(ScannersVerified),
            },
            Note(if web {
                SelectController
            } else {
                DisconnectOthers
            }),
            Risk,
            Continue(if web { ConnectController } else { Proceed }),
        ]),
        Stage::Programming => body.push(Programming),
        Stage::Reconnecting => body.push(Title(Reconnecting)),
        Stage::Restoring => body.extend([Title(Restoring), Windows(WindowsSerial)]),
        Stage::Reconnect(error) => {
            if let Some(why) = error {
                body.push(Alert(RestoreFailed, why))
            }
            body.extend([
                Title(ReconnectSame),
                Note(CancelClears),
                Continue(ConnectRestore),
            ]);
        }
        Stage::Recovery(why) if method.manual.is_some() => {
            body.extend([Alert(StopCopy, why), Link(super::MANUAL)])
        }
        Stage::Recovery(why) => body.extend([Alert(CheckConnection, why), Note(RecoverController)]),
        Stage::Done(error) if method.manual.is_some() => {
            if let Some(why) = error {
                body.push(Alert(CheckController, why))
            }
            body.extend([
                Title(InstallController),
                Note(WaitDrive),
                Note(CopyImage),
                Windows(WindowsSerial),
                Link(super::MANUAL),
                Copy,
            ]);
        }
        _ => {}
    }
    body
}
