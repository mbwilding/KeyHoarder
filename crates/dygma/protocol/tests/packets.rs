use dygma_protocol::{Error, HAS_KEYS, MAX_PAYLOAD, MAX_RF_SIZE, Packet, SLOT_SIZE, Side};

const RF_KEYS: &[u8] = &[0x44, 0x50, 10, 4, 5, 0x12, 1, 2, 0, 0, 128];

#[test]
fn spi_crc_includes_more_flag_and_excludes_padding() {
    let mut slot = [0xff; SLOT_SIZE];
    slot[..9].copy_from_slice(&[10, 1, 0x85, 0xc7, 1, 2, 0, 0, 128]);
    let packet = Packet::from_spi_slot(&slot).unwrap();
    assert!(packet.more);
    assert_eq!(packet.key_state(), Ok((Side::Left, [1, 2, 0, 0, 128])));
    let encoded = packet.to_spi_slot().unwrap();
    assert_eq!(encoded[..9], slot[..9]);
    assert_eq!(encoded[9..], [0; SLOT_SIZE - 9]);
    slot[2] ^= 0x80;
    assert_eq!(Packet::from_spi_slot(&slot), Err(Error::InvalidCrc));
}

#[test]
fn rf_consumes_one_frame_at_a_time() {
    let bytes = [RF_KEYS, RF_KEYS].concat();
    let (packet, rest) = Packet::from_rf(&bytes).unwrap();
    assert_eq!(rest, RF_KEYS);
    assert_eq!(packet.key_state(), Ok((Side::Right, [1, 2, 0, 0, 128])));
    assert_eq!(packet.write_rf(&mut [0; MAX_RF_SIZE]).unwrap(), RF_KEYS);
}

#[test]
fn invalid_frames_do_not_decode() {
    for len in 0..RF_KEYS.len() {
        assert_eq!(Packet::from_rf(&RF_KEYS[..len]), Err(Error::Truncated));
    }
    let mut bytes = RF_KEYS.to_vec();
    bytes[0] ^= 1;
    assert_eq!(Packet::from_rf(&bytes), Err(Error::InvalidDelimiter));
    bytes[0] ^= 1;
    bytes[6] ^= 1;
    assert_eq!(Packet::from_rf(&bytes), Err(Error::InvalidCrc));
    bytes[4] = 0xff;
    assert_eq!(Packet::from_rf(&bytes), Err(Error::InvalidLength));
}

#[test]
fn payload_boundaries_match_reference_crc() {
    let mut packet = Packet {
        command: 1,
        device: 5,
        more: false,
        payload: &[],
    };
    assert_eq!(packet.to_spi_slot().unwrap()[..4], [1, 5, 0, 0xd6]);
    let payload: [u8; MAX_PAYLOAD] = core::array::from_fn(|i| i as u8);
    packet = Packet {
        command: 0xfe,
        device: 3,
        more: false,
        payload: &payload,
    };
    let slot = packet.to_spi_slot().unwrap();
    assert_eq!(slot[3], 0x48);
    assert_eq!(Packet::from_spi_slot(&slot), Ok(packet));
    let mut out = [0; MAX_RF_SIZE];
    assert_eq!(packet.write_rf(&mut out).unwrap().len(), MAX_RF_SIZE);
    packet.payload = &[0; MAX_PAYLOAD + 1];
    assert_eq!(packet.to_spi_slot(), Err(Error::InvalidLength));
    assert_eq!(packet.write_rf(&mut out), Err(Error::InvalidLength));
}

#[test]
fn only_stock_half_snapshots_are_accepted() {
    let mut packet = Packet {
        command: HAS_KEYS,
        device: 0,
        more: false,
        payload: &[0; 5],
    };
    for (left, right) in [(1, 2), (3, 4), (9, 10)] {
        packet.device = left;
        assert_eq!(packet.key_state(), Ok((Side::Left, [0; 5])));
        packet.device = right;
        assert_eq!(packet.key_state(), Ok((Side::Right, [0; 5])));
    }
    packet.device = 5;
    assert_eq!(packet.key_state(), Err(Error::UnexpectedDevice));
    packet.device = 1;
    packet.payload = &[0; 10];
    assert_eq!(packet.key_state(), Err(Error::InvalidLength));
    packet.command = 2;
    assert_eq!(packet.key_state(), Err(Error::UnexpectedCommand));
}

#[test]
fn crc_matches_serial_division_for_every_command_and_payload_length() {
    let body: [u8; MAX_PAYLOAD] = core::array::from_fn(|i| (i * 37) as u8);
    for command in 0..=255 {
        for len in 0..=MAX_PAYLOAD {
            let packet = Packet {
                command,
                device: 2,
                more: command & 1 != 0,
                payload: &body[..len],
            };
            let mut slot = packet.to_spi_slot().unwrap();
            let actual = core::mem::take(&mut slot[3]);
            let mut remainder = 0u16;
            for &byte in &slot[..4 + len] {
                remainder ^= u16::from(byte);
                for _ in 0..8 {
                    remainder <<= 1;
                    if remainder >= 256 {
                        remainder ^= 0x107;
                    }
                }
            }
            assert_eq!(u16::from(actual), remainder);
        }
    }
}
