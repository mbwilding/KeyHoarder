use super::Keyboard;

const HEADER: &[u8; 13] = b"\x02\x01\x06\x03\x03\x12\x18\x03\x19\xc1\x03\x00\x09";

pub struct Advertisement {
    pub data: [u8; 31],
    pub len: usize,
}

impl Advertisement {
    pub const NAME_OFFSET: usize = HEADER.len();
}

impl Keyboard {
    /// Legacy HID advertising packet. Slots are zero based.
    pub const fn bluetooth_advertisement(
        &self,
        slot: Option<u8>,
        discoverable: bool,
    ) -> Advertisement {
        let mut data = [0; 31];
        let mut i = 0;
        while i < HEADER.len() {
            data[i] = HEADER[i];
            i += 1;
        }
        if !discoverable {
            data[2] = 0x04;
        }
        let available = data.len() - i - if slot.is_some() { 2 } else { 0 };
        let name = self.name.floor_char_boundary(available);
        let mut j = 0;
        while j < name {
            data[i] = self.name.as_bytes()[j];
            i += 1;
            j += 1;
        }
        if let Some(slot) = slot {
            assert!(slot < 9);
            data[i] = b' ';
            data[i + 1] = b'1' + slot;
            i += 2;
        }
        data[HEADER.len() - 2] = (i - HEADER.len() + 1) as u8;
        Advertisement { data, len: i }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BOARD;

    #[test]
    fn names_fit_and_keep_slot_numbers() {
        let board = Keyboard {
            name: "Test Split",
            ..BOARD
        };
        for slot in 0..5 {
            let packet = board.bluetooth_advertisement(Some(slot), false);
            assert_eq!(&packet.data[13..24], b"Test Split ");
            assert_eq!(packet.data[24], b'1' + slot);
            assert_eq!((packet.len, packet.data[2], packet.data[11]), (25, 4, 13));
        }
        let other = Keyboard {
            name: "Another Board XéLong",
            ..BOARD
        };
        let packet = other.bluetooth_advertisement(Some(2), true);
        assert_eq!(&packet.data[13..packet.len], b"Another Board X 3");
        assert_eq!(packet.data[2], 6);
    }
}
