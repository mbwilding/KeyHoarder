use super::*;

pub const BLE_REPORT: usize = 20;
pub const BLE_ID: u8 = 5;
pub const BLE_DESCRIPTOR: &[u8] = &[
    0x06,
    0x60,
    0xff,
    0x09,
    0x61,
    0xa1,
    0x01,
    0x85,
    BLE_ID,
    0x15,
    0,
    0x26,
    0xff,
    0,
    0x75,
    8,
    0x95,
    BLE_REPORT as u8,
    0x09,
    0x62,
    0x81,
    2,
    0x09,
    0x63,
    0x91,
    2,
    0xc0,
];

pub fn bluetooth_frames(
    id: u16,
    event: bool,
    message: &[u8],
) -> impl Iterator<Item = [u8; BLE_REPORT]> + '_ {
    const DATA: usize = BLE_REPORT - HEADER;
    let last = message.len().saturating_sub(1) / DATA;
    (0..=last).map(move |i| {
        let mut frame = [0; BLE_REPORT];
        let remaining = &message[i * DATA..];
        let len = remaining.len().min(DATA);
        let [lo, hi] = id.to_le_bytes();
        let flags =
            (u8::from(i == 0) * FIRST) | (u8::from(i == last) * LAST) | (u8::from(event) * EVENT);
        frame[..HEADER].copy_from_slice(&[flags, lo, hi, i as u8, len as u8]);
        frame[HEADER..HEADER + len].copy_from_slice(&remaining[..len]);
        frame
    })
}

impl<const N: usize> Assembler<N> {
    pub fn push_bluetooth(&mut self, frame: &[u8]) -> Result<Option<Message<'_>>, FrameError> {
        let valid = frame.len() == BLE_REPORT && {
            let flags = frame[0];
            let id = u16::from_le_bytes([frame[1], frame[2]]);
            let len = usize::from(frame[4]);
            flags & !(FIRST | LAST | EVENT) == 0
                && (id == 0) == (flags & EVENT != 0)
                && (flags & FIRST != 0) == (frame[3] == 0)
                && len <= BLE_REPORT - HEADER
                && (flags & LAST != 0 || len == BLE_REPORT - HEADER)
                && frame[HEADER + len..].iter().all(|&b| b == 0)
        };
        if !valid {
            self.active = false;
            return Err(FrameError::Header);
        }
        self.push(frame)
    }
}
