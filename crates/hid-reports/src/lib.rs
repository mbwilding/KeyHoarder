#![no_std]
#![forbid(unsafe_code)]

mod key;
pub use key::Key;

pub const KEYBOARD_REPORT_ID: u8 = 1;
pub const KEYBOARD_REPORT_BYTES: usize = 30;
const MOUSE: u8 = 2;
const SYSTEM: u8 = 4;
const RAW: u8 = 5;
pub const RAW_PAYLOAD: usize = 63;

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

pub fn raw_report(payload: &[u8]) -> Option<[u8; RAW_PAYLOAD + 1]> {
    let mut bytes = [0; RAW_PAYLOAD + 1];
    bytes[0] = RAW;
    bytes[1..]
        .get_mut(..payload.len())?
        .copy_from_slice(payload);
    Some(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputReport<'a> {
    Leds(u8),
    Raw(&'a [u8; RAW_PAYLOAD]),
}

impl<'a> OutputReport<'a> {
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        match bytes {
            [KEYBOARD_REPORT_ID, leds] => Some(Self::Leds(*leds)),
            [RAW, payload @ ..] => Some(Self::Raw(payload.try_into().ok()?)),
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
    fn raw_reports_are_fixed_size_and_zero_padded() {
        let report = raw_report(&[42, 27]).unwrap();
        assert_eq!(&report[..3], &[5, 42, 27]);
        assert_eq!(report[3..], [0; 61]);
        let payload = [0xab; 63];
        let report = raw_report(&payload).unwrap();
        assert_eq!(
            OutputReport::parse(&report),
            Some(OutputReport::Raw(&payload))
        );
        assert_eq!(raw_report(&[0; 64]), None);
    }

    #[test]
    fn host_outputs_require_matching_id_and_length() {
        assert_eq!(
            OutputReport::parse(&[1, 0x83]),
            Some(OutputReport::Leds(0x83))
        );
        for invalid in [
            &[][..],
            &[1],
            &[1, 0, 0],
            &[2, 1],
            &[4, 0],
            &[5; 63],
            &[5; 65],
        ] {
            assert_eq!(OutputReport::parse(invalid), None);
        }
    }
}
