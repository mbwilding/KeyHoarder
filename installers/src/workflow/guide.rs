use super::{Stage, Step, Target, dfu, plan};

#[derive(Clone, Copy)]
pub enum Prompt {
    ReadFailed,
    RetryConnection,
    Stopped,
    CableBoth,
    KeepBackup,
    PrepareScanners,
    InstallScanners,
    SaveFirst,
    KeepLayout,
    Check,
    CableAndPower,
    AutomaticBackup,
    StayInTab,
    StayInApp,
    Retry,
    Start,
    ChooseDevice,
    Checking,
    ReleaseKeys,
    Reading,
    ConfirmKey,
    CheckingScanners,
    ScannersVerified,
    RestartingController,
    ControllerFailed,
    SelectController,
    DisconnectOthers,
    ConnectController,
    Proceed,
    Reconnecting,
    Restoring,
    RestoreFailed,
    ReconnectSame,
    CancelClears,
    ConnectRestore,
    Identify,
    Compare,
    Erase,
    Write,
    Verify,
    Restart,
    Preserve,
    Defaults,
    KeepConnected,
    Update,
    Install,
    StopCopy,
    RecoverLoader,
    CheckConnection,
    RecoverController,
    CheckController,
    InstallController,
    WaitDrive,
    CopyImage,
    Verified,
    NotConnected,
}
pub enum Item<'a> {
    Title(Prompt),
    Instructions,
    Note(Prompt),
    Caution(Prompt),
    Alert(Prompt, &'a str),
    Link,
    Risk,
    Continue(Prompt),
    Save,
    Copy,
    Finish,
    Progress(Prompt, usize, usize),
    Scanner(&'static str, usize, usize),
    Programming,
}

pub fn guide(target: Target, state: &Stage, saved: bool) -> Vec<Item<'_>> {
    use Item::*;
    use Prompt::*;
    let method = plan(target);
    let web = cfg!(target_arch = "wasm32");
    let mut body = Vec::new();
    if let Stage::Stopped(why) = state {
        if method.inspect {
            return vec![Alert(ReadFailed, why), Continue(RetryConnection)];
        }
        body.push(Alert(Stopped, why));
    }
    match state {
        Stage::Start | Stage::Stopped(_) if method.manual_copy => {
            body.extend([Title(CableBoth), Note(KeepBackup), Link]);
            if saved {
                body.extend([Caution(PrepareScanners), Risk, Continue(InstallScanners)])
            } else {
                body.extend([Note(SaveFirst), Risk, Save])
            }
        }
        Stage::Start if method.inspect => {
            body.extend([Instructions, Note(KeepLayout), Continue(Check)])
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
            Step::Restart => body.push(Title(if method.manual_copy {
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
        Stage::Restoring => body.push(Title(Restoring)),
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
        Stage::Dfu(step, done, total) => {
            let label = match step {
                dfu::Step::Identify => Identify,
                dfu::Step::Compare => Compare,
                dfu::Step::Erase => Erase,
                dfu::Step::Write => Write,
                dfu::Step::Verify => Verify,
                dfu::Step::Restart => Restart,
            };
            body.push(Progress(label, *done, *total));
        }
        Stage::Confirm(data) => body.extend([
            Title(if data.is_update() { Preserve } else { Defaults }),
            Caution(KeepConnected),
            Risk,
            Continue(if data.is_update() { Update } else { Install }),
        ]),
        Stage::Recovery(why) if method.manual_copy => body.extend([Alert(StopCopy, why), Link]),
        Stage::Recovery(why) if method.inspect => {
            body.extend([Alert(Stopped, why), Note(RecoverLoader)])
        }
        Stage::Recovery(why) => body.extend([Alert(CheckConnection, why), Note(RecoverController)]),
        Stage::Done(error) if method.manual_copy => {
            if let Some(why) = error {
                body.push(Alert(CheckController, why))
            }
            body.extend([
                Title(InstallController),
                Note(WaitDrive),
                Note(CopyImage),
                Link,
                Copy,
            ]);
        }
        Stage::Done(error) if method.inspect => {
            body.push(Title(Verified));
            if let Some(why) = error {
                body.push(Alert(NotConnected, why))
            }
            body.push(Finish);
        }
        Stage::Done(_) | Stage::Source(_) | Stage::Fetching => {}
    }
    body
}
