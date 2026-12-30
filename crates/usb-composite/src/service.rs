use config_protocol::{LoaderStep, Maintenance, Reason, SaveState};

pub struct Policy {
    pub request: fn(Maintenance, SaveState) -> Result<Operation, Reason>,
    pub bluetooth: fn(keyboard_links::Telemetry) -> bool,
}

pub enum Operation {
    Notify,
    Stop,
    Confirm {
        step: LoaderStep,
        target: Maintenance,
        key: Key,
    },
}

pub enum Key {
    Primary,
    Alternate,
    Either,
}
