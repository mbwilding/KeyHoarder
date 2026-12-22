//! HID over GATT for one encrypted connection. Drop the session on disconnect.
use super::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID, MOUSE, OutputReport, SYSTEM};

const CONSUMER: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Input {
    Keyboard = KEYBOARD_REPORT_ID,
    Mouse = MOUSE,
    Consumer = CONSUMER,
    System = SYSTEM,
    BootKeyboard,
    BootMouse,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    Boot,
    #[default]
    Report,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidReport,
    PayloadTooSmall(usize),
}

#[derive(Default)]
pub struct Session {
    protocol: Protocol,
    subscriptions: u8,
    suspended: bool,
}

impl Session {
    pub fn keyboard_input(&self) -> Input {
        match self.protocol {
            Protocol::Report => Input::Keyboard,
            Protocol::Boot => Input::BootKeyboard,
        }
    }

    pub fn subscribed(&self, input: Input) -> bool {
        self.subscriptions & (1 << input as u8) != 0
    }

    pub fn subscribe(&mut self, input: Input, enabled: bool) {
        let bit = 1 << input as u8;
        if enabled {
            self.subscriptions |= bit;
        } else {
            self.subscriptions &= !bit;
        }
    }

    pub fn set_protocol(&mut self, protocol: Protocol) {
        self.protocol = protocol;
    }

    pub fn suspend(&mut self, suspended: bool) {
        self.suspended = suspended;
    }

    pub fn leds(&self, protocol: Protocol, value: &[u8]) -> Option<OutputReport> {
        match value {
            [leds] if self.protocol == protocol => Some(OutputReport::Leds(*leds)),
            _ => None,
        }
    }

    /// The caller retains the report until notify succeeds.
    pub fn send<T>(
        &self,
        report: &[u8],
        payload_limit: usize,
        notify: impl FnOnce(Input, &[u8]) -> T,
    ) -> Result<Option<T>, Error> {
        let Some((&id, data)) = report.split_first() else {
            return Err(Error::InvalidReport);
        };
        let mut boot = [0u8; 8];
        let (input, value) = match (id, data.len(), self.protocol) {
            (KEYBOARD_REPORT_ID, n, protocol) if n == KEYBOARD_REPORT_BYTES - 1 => match protocol {
                Protocol::Report => (Input::Keyboard, data),
                Protocol::Boot => {
                    boot[0] = data[0];
                    let mut slots = boot[2..].iter_mut();
                    for usage in 4u8..=0xdd {
                        if data[1 + usize::from(usage / 8)] & (1 << (usage % 8)) != 0 {
                            let Some(slot) = slots.next() else {
                                boot[2..].fill(1);
                                break;
                            };
                            *slot = usage;
                        }
                    }
                    (Input::BootKeyboard, &boot[..])
                }
            },
            (MOUSE, 5, Protocol::Report) => (Input::Mouse, data),
            (MOUSE, 5, Protocol::Boot) => {
                boot[..3].copy_from_slice(&data[..3]);
                boot[0] &= 7;
                (Input::BootMouse, &boot[..3])
            }
            (CONSUMER, 8, Protocol::Report) => (Input::Consumer, data),
            (SYSTEM, 1, Protocol::Report) => (Input::System, data),
            (CONSUMER, 8, Protocol::Boot) | (SYSTEM, 1, Protocol::Boot) => return Ok(None),
            _ => return Err(Error::InvalidReport),
        };
        if self.suspended || !self.subscribed(input) {
            return Ok(None);
        }
        if value.len() > payload_limit {
            return Err(Error::PayloadTooSmall(value.len()));
        }
        Ok(Some(notify(input, value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboard(usages: &[u8]) -> [u8; KEYBOARD_REPORT_BYTES] {
        let mut report = [0; KEYBOARD_REPORT_BYTES];
        report[0] = KEYBOARD_REPORT_ID;
        report[1] = 0x82;
        for &usage in usages {
            report[2 + usize::from(usage / 8)] |= 1 << (usage % 8);
        }
        report
    }

    #[test]
    fn every_key_and_rollover_in_boot_protocol() {
        let mut session = Session::default();
        session.set_protocol(Protocol::Boot);
        session.subscribe(Input::BootKeyboard, true);
        for key in 4..=0xdd {
            assert_eq!(
                session.send(&keyboard(&[key]), 20, |i, b| {
                    assert_eq!(i, Input::BootKeyboard);
                    assert_eq!(b, [0x82, 0, key, 0, 0, 0, 0, 0]);
                }),
                Ok(Some(()))
            );
        }
        for n in 0..=7 {
            let report = keyboard(&[4, 5, 6, 7, 8, 9, 10][..n]);
            let mut expected = [0; 6];
            if n > 6 {
                expected.fill(1);
            } else {
                expected[..n].copy_from_slice(&[4, 5, 6, 7, 8, 9][..n]);
            }
            assert_eq!(
                session.send(&report, 8, |_, b| assert_eq!(b[2..], expected)),
                Ok(Some(()))
            );
        }
    }

    #[test]
    fn report_values_exclude_ids_and_never_truncate() {
        let mut session = Session::default();
        let keys = keyboard(&[4, 0xdd]);
        for (input, report) in [
            (Input::Keyboard, &keys[..]),
            (Input::Consumer, &[3, 1, 2, 3, 4, 5, 6, 7, 8]),
            (Input::Mouse, &[2, 31, 1, 2, 3, 4]),
            (Input::System, &[4, 1]),
        ] {
            session.subscribe(input, true);
            let n = report.len() - 1;
            assert_eq!(
                session.send(report, n - 1, |_, _| ()),
                Err(Error::PayloadTooSmall(n))
            );
            assert_eq!(
                session.send(report, n, |i, b| i == input && b == &report[1..]),
                Ok(Some(true))
            );
            assert_eq!(
                session.send(&report[..n], n, |_, _| ()),
                Err(Error::InvalidReport)
            );
        }
        session.set_protocol(Protocol::Boot);
        session.subscribe(Input::BootMouse, true);
        assert_eq!(
            session.send(&[2, 31, 1, 2, 3, 4], 3, |i, b| i == Input::BootMouse
                && b == [7, 1, 2]),
            Ok(Some(true))
        );
        assert_eq!(session.send(&[4, 1], 20, |_, _| ()), Ok(None));
    }

    #[test]
    fn subscriptions_are_per_connection_and_suspend_preserves_them() {
        let mut session = Session::default();
        let send =
            |session: &Session| session.send(&keyboard(&[26]), 29, |_, _| Err::<(), _>("busy"));
        assert_eq!(send(&session), Ok(None));
        session.subscribe(Input::Keyboard, true);
        session.suspend(true);
        assert_eq!(send(&session), Ok(None));
        session.suspend(false);
        assert_eq!(send(&session), Ok(Some(Err("busy"))));
        assert_eq!(session.leds(Protocol::Boot, &[2]), None);
        assert_eq!(session.leds(Protocol::Report, &[1, 2]), None);
        assert_eq!(
            session.leds(Protocol::Report, &[2]),
            Some(OutputReport::Leds(2))
        );
        session.subscribe(Input::Keyboard, false);
        assert_eq!(send(&session), Ok(None));
    }
}
