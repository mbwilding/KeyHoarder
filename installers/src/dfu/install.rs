use super::Inspection;
#[cfg(not(target_arch = "wasm32"))]
use crate::dfu::native as usb;
#[cfg(target_arch = "wasm32")]
use crate::dfu::web as usb;
use crate::{
    Package, Target, dfu,
    workflow::{Item, Outcome, Progress, Prompt, Stage},
};
use std::sync::Arc;

pub(crate) enum Action {
    Inspect,
    Program(Arc<Inspection>),
}
impl Action {
    pub(crate) fn start(stage: &Stage) -> Option<Self> {
        match stage {
            Stage::Start | Stage::Stopped(_) => Some(Self::Inspect),
            Stage::Confirm(data) => Some(Self::Program(data.clone())),
            _ => None,
        }
    }
    pub(crate) fn initial(&self) -> Stage {
        match self {
            Action::Inspect => Stage::Dfu(dfu::Step::Identify, 0, 0),
            Action::Program(_) => Stage::Dfu(dfu::Step::Compare, 0, 0),
        }
    }
    pub(crate) async fn execute(
        self,
        package: &Package,
        target: Target,
        mut show: impl FnMut(Progress),
    ) -> Outcome {
        Outcome::Stage(match self {
            Action::Inspect => match usb::inspect(target, |s, n, total| {
                show(Progress::Stage(Stage::Dfu(s, n, total)))
            })
            .await
            {
                Ok(data) => Stage::Confirm(Arc::new(data)),
                Err(why) => Stage::Stopped(why),
            },
            Action::Program(data) => match usb::install(package, &data, |s, n, total| {
                show(Progress::Stage(Stage::Dfu(s, n, total)))
            })
            .await
            {
                Ok(()) => Stage::Done(None),
                Err(why) => Stage::Recovery(why),
            },
        })
    }
}

pub(crate) fn guide(state: &Stage) -> Vec<Item<'_>> {
    use Item::*;
    use Prompt::*;
    let mut body = Vec::new();
    match state {
        Stage::Stopped(why) => body.extend([Alert(ReadFailed, why), Continue(RetryConnection)]),
        Stage::Start => body.extend([Instructions, Note(KeepLayout), Continue(Check)]),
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
        Stage::Recovery(why) => body.extend([Alert(Stopped, why), Note(RecoverLoader)]),
        Stage::Done(error) => {
            body.push(Title(Verified));
            if let Some(why) = error {
                body.push(Alert(NotConnected, why))
            }
            body.push(Finish);
        }

        _ => {}
    }
    body
}
