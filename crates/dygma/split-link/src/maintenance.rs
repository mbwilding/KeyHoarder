use config_protocol::{LoaderStep::Confirm, Maintenance, Reason, SaveState};
use dygma_protocol::{Recovery, Side};
use usb_composite::service::{Key, Operation, Policy};

pub fn policy<const SCANNERS: bool>() -> Policy {
    Policy {
        request: request::<SCANNERS>,
        bluetooth: |links| links.left.wired() && links.right.wired(),
    }
}

fn request<const SCANNERS: bool>(
    action: Maintenance,
    saved: SaveState,
) -> Result<Operation, Reason> {
    use Maintenance::*;
    let (step, target, key) = match action {
        RestartController => return Ok(Operation::Stop),
        RestartHalves => return Ok(Operation::Notify),
        LeftRecovery(step) if SCANNERS => (step, LeftRecovery(Confirm), Key::Alternate),
        RightRecovery(step) if SCANNERS => (step, RightRecovery(Confirm), Key::Primary),
        UpdateHalves(step) if SCANNERS => {
            if !matches!(saved, SaveState::Loaded | SaveState::Saved) {
                return Err(Reason::Busy);
            }
            (step, UpdateHalves(Confirm), Key::Either)
        }
        _ => return Err(Reason::Unsupported),
    };
    Ok(Operation::Confirm { step, target, key })
}

pub trait DefyMaintenance {
    fn take_half_restart(&self) -> bool;
    fn recovery_requested(&self) -> Option<Recovery>;
}

impl DefyMaintenance for usb_composite::Maintenance {
    fn take_half_restart(&self) -> bool {
        self.take_notification() == Some(Maintenance::RestartHalves)
    }

    fn recovery_requested(&self) -> Option<Recovery> {
        match self.stopped_for()? {
            Maintenance::LeftRecovery(Confirm) => Some(Recovery::Half(Side::Left)),
            Maintenance::RightRecovery(Confirm) => Some(Recovery::Half(Side::Right)),
            Maintenance::UpdateHalves(Confirm) => Some(Recovery::Update),
            _ => None,
        }
    }
}
