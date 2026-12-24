//! Offline replay of the 2.6.0 CommunicationsN2 connection selector.

#![no_std]

pub mod channel;
pub mod hands;
#[cfg(any(feature = "host-model", feature = "rf-replay"))]
pub mod inputs;
pub mod link;
pub mod samples;

const CHECK_MS: u32 = 250;
const USB_TIMEOUT_MS: u32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ble {
    #[default]
    Off,
    Initialised,
    Advertising,
    Connected,
}

#[derive(Clone, Copy, Default)]
pub struct Signals {
    pub usb_ready: bool,
    pub vbus: Option<bool>,
    pub ble: Ble,
    pub rf_started: bool,
    pub wireless_board: bool,
    pub connectors: [bool; 2],
    pub battery_status: [u8; 2],
    pub pairing_pressed: bool,
    pub request_host: bool,
    pub request_mode: bool,
}

impl Signals {
    fn dock_ready(&self) -> bool {
        self.connectors[0] != self.connectors[1]
            && !self.battery_status.iter().any(|&s| matches!(s, 1 | 2))
    }

    fn docked(&self) -> bool {
        self.wireless_board
            && !self.usb_ready
            && self.vbus != Some(true)
            && self.ble == Ble::Off
            && !self.pairing_pressed
            && self.dock_ready()
    }

    pub fn automatic_ble_after(&self, stable_ms: u32) -> bool {
        stable_ms > USB_TIMEOUT_MS && self.automatic_ble()
    }

    pub fn automatic_ble(&self) -> bool {
        !self.rf_started && self.vbus == Some(false) && self.docked()
    }

    pub fn requests_ble_restart(&self, key: u16, state: u8) -> bool {
        const BLUETOOTH_PAIRING: u16 = 0xd35d;
        self.ble == Ble::Off
            && self.wireless_board
            && self.connectors.contains(&true)
            && key == BLUETOOTH_PAIRING
            && state & 3 == 2
    }

    pub fn host_status(&self, connected: bool) -> [u8; 4] {
        [
            connected as u8,
            (self.ble != Ble::Off) as u8,
            (self.connectors == [true, true]) as u8,
            0,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    StartRf,
    StartBleAndClearForce,
    Reset,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Effects {
    pub action: Option<Action>,
    pub notify_host: Option<bool>,
    pub refresh_mode: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    SetTimer,
    CheckForce,
    InitialiseBle,
    CheckUsb,
    Notify,
    Board,
    Timeout,
    Connectors,
    Pairing,
    Reset,
    Idle,
}

pub struct Selector {
    phase: Phase,
    dock: Option<(bool, u32)>,
    pub force: bool,
    pub denied: bool,
    pub last_check: u32,
    pub host: bool,
    pub notified: bool,
    pub host_requested: bool,
    pub mode_requested: bool,
}

impl Selector {
    pub fn new(force_ble: bool) -> Self {
        Self {
            phase: Phase::SetTimer,
            dock: None,
            force: force_ble,
            denied: false,
            last_check: 0,
            host: false,
            notified: false,
            host_requested: false,
            mode_requested: false,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    fn notify(&mut self, effects: &mut Effects) {
        effects.notify_host = Some(self.host);
        self.notified = self.host;
        self.host_requested = false;
    }

    pub fn step(&mut self, now: u32, signals: Signals) -> Effects {
        self.advance(now, signals, false)
    }

    pub fn step_with_events(&mut self, now: u32, signals: Signals) -> Effects {
        use Phase::*;
        if self.phase == Idle {
            return self.step(now, signals);
        }
        if signals.rf_started && self.force {
            self.phase = Reset;
        } else if self.force {
            return self.step(now, signals);
        }
        if signals.rf_started && signals.vbus == Some(false) && signals.docked() {
            let left = signals.connectors[0];
            match self.dock {
                Some((side, since)) if side == left => {
                    if now.wrapping_sub(since) >= USB_TIMEOUT_MS {
                        self.phase = Reset;
                    }
                }
                _ => self.dock = Some((left, now)),
            }
        } else {
            self.dock = None;
        }
        let ready =
            signals.usb_ready && !self.host && !signals.pairing_pressed && signals.ble == Ble::Off;
        match self.phase {
            Notify if self.host && !signals.usb_ready && signals.ble == Ble::Off => {
                self.phase = CheckUsb;
                return self.advance(now, signals, true);
            }
            Board | Timeout | Connectors | InitialiseBle if ready => self.phase = CheckUsb,
            CheckUsb if self.denied && !self.host && signals.automatic_ble() => {
                self.denied = false;
                self.phase = Connectors;
            }
            Connectors | InitialiseBle => {
                self.denied = !signals.automatic_ble();
                if self.denied {
                    self.phase = Pairing;
                }
            }
            _ => (),
        }
        self.advance(now, signals, ready)
    }

    fn advance(&mut self, now: u32, signals: Signals, usb_changed: bool) -> Effects {
        use Phase::*;
        let mut effects = Effects::default();
        self.host_requested |= signals.request_host;
        self.mode_requested |= signals.request_mode;
        match self.phase {
            SetTimer => self.phase = CheckForce,
            CheckForce => self.phase = if self.force { InitialiseBle } else { CheckUsb },
            InitialiseBle => {
                effects.action = Some(Action::StartBleAndClearForce);
                self.denied = false;
                self.phase = CheckUsb;
            }
            CheckUsb => {
                if !usb_changed && now.wrapping_sub(self.last_check) < CHECK_MS {
                    return effects;
                }
                self.last_check = now;
                self.host = signals.usb_ready || signals.ble != Ble::Off;
                if !self.host {
                    self.phase = Board;
                } else {
                    if matches!(signals.ble, Ble::Connected | Ble::Advertising) {
                        if !signals.connectors.contains(&true) {
                            self.phase = Reset;
                        }
                        effects.refresh_mode += 1;
                    }
                    if signals.pairing_pressed {
                        self.phase = Idle;
                        return effects;
                    }
                }
                if self.notified != self.host || self.host_requested {
                    self.phase = Notify;
                }
                if self.mode_requested && (!self.host || !self.force) {
                    self.mode_requested = false;
                    effects.refresh_mode += u8::from(self.host);
                }
            }
            Notify => {
                if self.host {
                    if signals.ble == Ble::Off {
                        if !signals.rf_started {
                            effects.action = Some(Action::StartRf);
                        }
                        effects.refresh_mode += 1;
                    }
                    self.phase = Pairing;
                } else {
                    self.last_check = now;
                    self.phase = Board;
                }
                self.notify(&mut effects);
            }
            Board => {
                self.phase = if signals.wireless_board {
                    Timeout
                } else {
                    CheckUsb
                }
            }
            Timeout => {
                // Stock recreates usbConnectionTime as zero on each call.
                self.phase = if (now > USB_TIMEOUT_MS && signals.ble == Ble::Off) || self.force {
                    Connectors
                } else {
                    CheckUsb
                };
            }
            Connectors => {
                if !signals.dock_ready() {
                    self.denied = true;
                    self.phase = Pairing;
                } else if !self.denied {
                    self.phase = InitialiseBle;
                }
            }
            Pairing => {
                self.phase = if signals.pairing_pressed {
                    Reset
                } else {
                    CheckUsb
                }
            }
            Reset => {
                effects.action = Some(Action::Reset);
                self.phase = Idle;
            }
            Idle if self.host != self.notified || self.host_requested => {
                effects.refresh_mode += 1;
                self.notify(&mut effects);
            }
            Idle => (),
        }
        effects
    }
}

pub fn radio_power_dbm(stored: u8) -> Option<u8> {
    match stored {
        0 | 0xff => Some(0),
        1 => Some(4),
        2 => Some(8),
        _ => None,
    }
}

pub fn connection_frames(status: &[u8; 4]) -> [dygma_protocol::Packet<'_>; 2] {
    let configuration = dygma_protocol::Packet {
        command: 51,
        device: 0,
        more: false,
        payload: &[0],
    };
    [configuration, host_frame(status)]
}

pub fn host_frame(status: &[u8; 4]) -> dygma_protocol::Packet<'_> {
    dygma_protocol::Packet {
        command: 52,
        device: 0,
        more: false,
        payload: status,
    }
}

#[cfg(all(test, feature = "host-model"))]
mod tests;
