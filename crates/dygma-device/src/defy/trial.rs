//! One controller restart to test a radio, one to report the result over USB.
use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Mode {
    Rf = 1,
    Ble = 2,
    Pair = 3,
    Devices = 4,
    Bluetooth = 5,
}

impl Mode {
    pub fn typing(self) -> bool {
        matches!(self, Self::Pair | Self::Devices | Self::Bluetooth)
    }

    pub fn deadline(self) -> u32 {
        match self {
            Self::Devices | Self::Bluetooth => typing::DEVICE_DEADLINE,
            Self::Pair => typing::DEADLINE,
            Self::Rf | Self::Ble => 15,
        }
    }
}

pub mod rf_typing {
    const TAG: u32 = 0xa500_0000;
    const MAX: u16 = 0xfff;

    pub fn encode([left, right]: [u16; 2]) -> u32 {
        TAG | u32::from(left.min(MAX)) | (u32::from(right.min(MAX)) << 12)
    }

    pub fn decode(detail: u32) -> Option<[u16; 2]> {
        (detail >> 24 == TAG >> 24).then_some([detail as u16 & MAX, (detail >> 12) as u16 & MAX])
    }
}

pub mod typing {
    pub const MENU_SECONDS: u32 = 30;
    pub const SECONDS: u32 = 180;
    pub const DEADLINE: u32 = SECONDS + 110;
    pub const REPORTS: u32 = (1 << 14) - 1;
    pub const CORNERS: u32 = 1 << 14;
    pub const EXPIRED: u32 = 1 << 15;
    // The menu restarts after each of at most five removals.
    pub const DEVICE_DEADLINE: u32 = DEADLINE + 6 * MENU_SECONDS;
    const _: () = assert!(DEVICE_DEADLINE < 512);
}

pub mod storage {
    pub const NO_VBUS: u32 = 1;
    pub const REMOVED: u32 = 2;
    pub const POWER_WARNING: u32 = 3;
    pub const USB_RESET: u32 = 4;
    pub const WATCHDOG: u32 = 5;
    pub const USB_ACTIVE: u32 = 6;
    pub const USB_NOT_READY: u32 = 7;
    pub const LOADER: u32 = 8;
}

pub mod menu {
    pub const READY: u32 = 1 << 2;
    pub const PRESSED: u32 = 1 << 3;
    pub const SELECTING: u32 = 1 << 4;
    pub const INTERRUPTED: u32 = 1 << 5;
}

pub mod entry {
    pub const REQUEST: u32 = 0x13;
    pub const INITIAL_RELEASE: u32 = 0x14;
    pub const EMPTY: u32 = 0x15;
    pub const FINAL_RELEASE: u32 = 0x16;
    pub const INCOMPLETE: u32 = 0x17;
    pub const SUBMITTED: u32 = 0x19;
    pub const IGNORED: u32 = 1 << 11;
    pub const EARLY: u32 = 1 << 12;
    pub const CORRECTED: u32 = 1 << 13;
    pub const COUNTERS: u32 = 1 << 15;
}

pub fn with_reconnects(detail: u32, start: [u16; 2], end: [u16; 2]) -> u32 {
    let change = |i: usize| u32::from(end[i].saturating_sub(start[i]).min(255));
    (detail & 0xffff) | change(0) << 16 | change(1) << 24
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage(u32);

impl Stage {
    pub const ROUTE: Self = Self(1);
    pub const STACK: Self = Self(2);
    pub const RESOURCES: Self = Self(3);
    pub const ENABLE: Self = Self(4);
    pub const EVENTS: Self = Self(5);
    pub const CONFIG: Self = Self(6);
    pub const MEMORY: Self = Self(7);
    pub const SERVICE: Self = Self(8);
    pub const CHARACTERISTIC: Self = Self(9);
    pub const DESCRIPTOR: Self = Self(10);
    pub const ADVERTISING: Self = Self(11);
    pub const START: Self = Self(12);
    pub const RECEIVE: Self = Self(13);
    pub const TIMEOUT: Self = Self(14);
    pub const STOP: Self = Self(15);
    pub const FAULT: Self = Self(16);
    pub const COMPLETE: Self = Self(17);
    pub const SETTINGS: Self = Self(18);
    pub const CONNECT: Self = Self(19);
    pub const SECURITY: Self = Self(20);
    pub const PASSKEY: Self = Self(21);
    pub const HID: Self = Self(22);
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            [
                "unknown",
                "vector routing",
                "stack check",
                "resources",
                "enable",
                "events",
                "configuration",
                "memory",
                "HID service",
                "characteristic",
                "descriptor",
                "advertising",
                "start",
                "receive",
                "timeout",
                "stop",
                "fault",
                "complete",
                "load settings",
                "connection",
                "authentication",
                "passkey",
                "keyboard reports",
            ][self.0 as usize],
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub mode: Mode,
    pub stage: Stage,
    pub result: u32,
    pub detail: u32,
}

impl Report {
    pub fn passed(self) -> bool {
        self.stage == Stage::COMPLETE && self.result == 0
    }

    pub fn bytes(self) -> [u8; 16] {
        let mut bytes = [0; 16];
        for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(self.words()) {
            *chunk = word.to_le_bytes();
        }
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let data: &[u8; 16] = bytes.try_into().ok()?;
        Self::decode(
            data.as_chunks::<4>()
                .0
                .first_chunk::<4>()?
                .map(u32::from_le_bytes),
        )
    }

    fn words(self) -> [u32; 4] {
        [self.mode as u32, self.stage.0, self.result, self.detail]
    }

    fn decode([mode, stage, result, detail]: [u32; 4]) -> Option<Self> {
        let mode = match mode {
            1 => Mode::Rf,
            2 => Mode::Ble,
            3 => Mode::Pair,
            4 => Mode::Devices,
            5 => Mode::Bluetooth,
            _ => return None,
        };
        (1..=Stage::HID.0).contains(&stage).then_some(Self {
            mode,
            stage: Stage(stage),
            result,
            detail,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mail {
    Dock,
    Run(Mode),
    Result(Report),
}

impl Mail {
    pub fn encode(self) -> [u32; 6] {
        let [a, b, c, d] = match self {
            Self::Dock => [6, 0, 0, 0],
            Self::Run(mode) => [mode as u32, 0, 0, 0],
            Self::Result(report) => report.words(),
        };
        [0x4459_4701, a, b, c, d, !(a ^ b ^ c ^ d)]
    }

    pub fn decode(words: [u32; 6]) -> Option<Self> {
        let [0x4459_4701, a, b, c, d, sum] = words else {
            return None;
        };
        if sum != !(a ^ b ^ c ^ d) {
            return None;
        }
        match [a, b, c, d] {
            [1, 0, 0, 0] => Some(Self::Run(Mode::Rf)),
            [2, 0, 0, 0] => Some(Self::Run(Mode::Ble)),
            [3, 0, 0, 0] => Some(Self::Run(Mode::Pair)),
            [4, 0, 0, 0] => Some(Self::Run(Mode::Devices)),
            [5, 0, 0, 0] => Some(Self::Run(Mode::Bluetooth)),
            [6, 0, 0, 0] => Some(Self::Dock),
            data => Report::decode(data).map(Self::Result),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rf_typing_counts_are_distinct_from_gateway_turns() {
        assert_eq!(rf_typing::decode(0x0301_1234), None);
        for (raw, expected) in [([0, 12], [0, 12]), ([100, 65535], [100, 4095])] {
            assert_eq!(rf_typing::decode(rf_typing::encode(raw)), Some(expected));
        }
    }

    #[test]
    fn a_torn_request_or_result_cannot_start_a_trial() {
        for mode in [
            Mode::Rf,
            Mode::Ble,
            Mode::Pair,
            Mode::Devices,
            Mode::Bluetooth,
        ] {
            let report = Report {
                mode,
                stage: Stage::COMPLETE,
                result: 0,
                detail: 91,
            };
            assert_eq!(Report::from_bytes(&report.bytes()), Some(report));
            assert!(Report::from_bytes(&report.bytes()[..15]).is_none());
            for mail in [Mail::Run(mode), Mail::Result(report), Mail::Dock] {
                assert_eq!(Mail::decode(mail.encode()), Some(mail));
                for i in 0..192 {
                    let mut words = mail.encode();
                    words[i / 32] ^= 1 << (i % 32);
                    assert_eq!(Mail::decode(words), None);
                }
            }
        }
        assert_eq!(Mail::decode([0; 6]), None);
        assert_eq!(Mail::decode([!0; 6]), None);
    }
}
