#![no_std]
#![forbid(unsafe_code)]

pub mod bluetooth;
mod key;
pub mod names;

pub const fn is_consumer(code: u16) -> bool {
    code & 0xe800 == 0x4800 && code & 0x03ff != 0
}

pub use key::Key;

/// Keyboard, mouse, consumer and system reports without vendor report 5.
pub const REPORT_MAP: &[u8] = include_bytes!("../../../fixtures/defy-usb/report_descriptor.bin")
    .split_at(200)
    .0;
pub const KEYBOARD_REPORT_ID: u8 = 1;
pub const KEYBOARD_REPORT_BYTES: usize = 30;
const MOUSE: u8 = 2;
const SYSTEM: u8 = 4;

pub fn mouse_report(buttons: u8, x: i8, y: i8, wheel: i8, pan: i8) -> [u8; 6] {
    let delta = |v: i8| v.max(-127) as u8;
    [
        MOUSE,
        buttons & 0x1f,
        delta(x),
        delta(y),
        delta(wheel),
        delta(pan),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SystemControl {
    Released = 0,
    PowerDown = 1,
    Sleep = 2,
    WakeUp = 3,
}

impl SystemControl {
    pub fn report(self) -> [u8; 2] {
        [SYSTEM, self as u8]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputReport {
    Leds(u8),
}

impl OutputReport {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [KEYBOARD_REPORT_ID, leds] => Some(Self::Leds(*leds)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_masks_padding_and_limits_signed_deltas() {
        assert_eq!(
            mouse_report(0xff, -128, 127, -1, 1),
            [2, 0x1f, 0x81, 0x7f, 0xff, 1]
        );
        assert_eq!(mouse_report(0, 0, 0, 0, 0), [2, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn system_control_uses_two_bit_selectors() {
        assert_eq!(SystemControl::Released.report(), [4, 0]);
        assert_eq!(SystemControl::PowerDown.report(), [4, 1]);
        assert_eq!(SystemControl::Sleep.report(), [4, 2]);
        assert_eq!(SystemControl::WakeUp.report(), [4, 3]);
    }

    #[test]
    fn host_outputs_require_matching_id_and_length() {
        assert_eq!(
            OutputReport::parse(&[1, 0x83]),
            Some(OutputReport::Leds(0x83))
        );
        for invalid in [&[][..], &[1], &[1, 0, 0], &[2, 1], &[4, 0], &[5; 64]] {
            assert_eq!(OutputReport::parse(invalid), None);
        }
    }
}
