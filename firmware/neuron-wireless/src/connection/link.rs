//! One stock ComSide turn followed by its ComN2Side transport decision.
pub(super) const IS_ALIVE: u8 = 1;
pub(super) const CONNECTED: u8 = 2;
pub(super) const DISCONNECTED: u8 = 3;
const PROBE_US: u64 = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Wired,
    Rf,
    BleRelay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Detached,
    Connecting,
    Connected,
    Disconnecting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handshake {
    #[default]
    Idle,
    Probe,
    Wait(u64),
    Ready,
    Disconnect,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Signals {
    pub spi: bool,
    pub rf: bool,
    pub command: Option<u8>,
    pub can_send: bool,
    pub wrong_device: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Effects {
    pub send: Option<u8>,
    pub read: bool,
    pub callback: Option<u8>,
    pub detach: bool,
    pub unregister_spi: bool,
}

#[derive(Default)]
pub struct Link {
    pub state: State,
    pub mode: Option<Backend>,
    pub handshake: Handshake,
    pub(crate) reconnect: bool,
    pub(crate) disconnect: bool,
    pub(crate) mismatch: bool,
    backend: Backend,
}

impl Link {
    pub fn enable(&mut self, backend: Backend) {
        self.backend = backend;
        self.reconnect = true;
    }

    pub fn step(&mut self, now_us: u64, s: Signals) -> Effects {
        use Handshake::*;
        use State::*;
        let mut e = Effects::default();
        let up = match self.mode {
            Some(Backend::Rf) => s.rf,
            Some(_) => s.spi,
            None => false,
        };
        let stop = self.disconnect || self.mismatch || !up;
        match self.handshake {
            Idle => (),
            Probe | Wait(_) if stop => e.detach = true,
            Probe => {
                e.send = Some(IS_ALIVE);
                if s.can_send {
                    self.handshake = Wait(now_us.wrapping_add(PROBE_US));
                }
            }
            Wait(deadline) if now_us >= deadline => self.handshake = Probe,
            Ready if stop => self.handshake = Disconnect,
            Wait(_) | Ready => {
                e.read = true;
                if let Some(command) = s.command {
                    if s.wrong_device {
                        self.mismatch = true;
                    } else if self.handshake == Ready {
                        if command == IS_ALIVE {
                            self.handshake = Probe;
                        } else {
                            e.callback = Some(command);
                        }
                    } else if command == CONNECTED {
                        e.send = Some(CONNECTED);
                        if s.can_send {
                            self.handshake = Ready;
                            e.callback = Some(CONNECTED);
                        }
                    }
                }
            }
            Disconnect => {
                e.detach = true;
                e.callback = Some(DISCONNECTED);
            }
        }
        if e.detach {
            self.handshake = Idle;
            self.disconnect = false;
            self.mismatch = false;
        }
        let restart = self.reconnect || self.handshake == Idle;
        match self.state {
            Detached => {
                self.mode = if s.spi {
                    Some(if self.backend == Backend::BleRelay {
                        Backend::BleRelay
                    } else {
                        Backend::Wired
                    })
                } else if s.rf && self.backend == Backend::Rf {
                    Some(Backend::Rf)
                } else {
                    None
                };
                if self.mode.is_some() {
                    self.state = Connecting;
                    self.handshake = Probe;
                }
            }
            Connecting if self.handshake == Ready && up => self.state = Connected,
            Connecting | Connected
                if restart
                    || (self.state == Connected && self.mode == Some(Backend::Rf) && s.spi) =>
            {
                self.disconnect = self.handshake != Idle;
                self.state = Disconnecting;
            }
            Disconnecting if self.handshake == Idle => {
                e.unregister_spi = self.mode != Some(Backend::Rf);
                self.reconnect = false;
                self.state = Detached;
                self.mode = None;
            }
            _ => (),
        }
        e
    }
}
