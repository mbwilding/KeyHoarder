#![cfg(feature = "rescue")]

use dygma_half_loader::rescue::{Boundary, Mode, Side, WINDOW};

fn range(start: u32, len: u32) -> [u8; 8] {
    let mut bytes = [0; 8];
    bytes[..4].copy_from_slice(&start.to_le_bytes());
    bytes[4..].copy_from_slice(&len.to_le_bytes());
    bytes
}

#[test]
fn only_the_selected_loader_can_receive_the_known_operations() {
    for address in 0..=127 {
        for op in 0..=255 {
            for (side, addr) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
                let mut gate = Boundary::new(side);
                let accepted = gate.check(address, &[op]).is_ok();
                assert_eq!(accepted, address == addr && b"BIRWEVF".contains(&op));
                assert_eq!(gate.check_read(address, 256).is_ok(), address == addr);
                assert!(gate.check_read(address, 257).is_err());
            }
        }
    }
}

#[test]
fn reads_and_mutations_cannot_escape_their_respective_regions() {
    for (op, len, last) in [
        (b'R', 256, 0x3af00),
        (b'E', 4096, 0x8000),
        (b'W', 256, 0x8f00),
    ] {
        for start in [
            0,
            0x4fff,
            0x5000,
            0x5001,
            last,
            last + 1,
            last + len,
            u32::MAX,
        ] {
            for size in [0, len, len + 1, u32::MAX] {
                let mut gate = Boundary::new(Side::Right);
                gate.check(0x5b, &[op]).unwrap();
                let allowed = (start == 0x5000 || start == last) && size == len;
                assert_eq!(gate.check(0x5b, &range(start, size)).is_ok(), allowed);
            }
        }
    }
}

#[test]
fn a_write_needs_a_fresh_command_and_one_whole_block() {
    let mut gate = Boundary::new(Side::Right);
    let address = range(0x5000, 256);
    assert!(gate.check(0x5b, &address).is_err());
    assert!(gate.check(0x5b, &[0; 256]).is_err());
    for len in [255, 256, 257] {
        gate.check(0x5b, b"W").unwrap();
        gate.check(0x5b, &address).unwrap();
        assert_eq!(gate.check(0x5b, &[0; 257][..len]).is_ok(), len == 256);
        assert!(gate.check(0x5b, &[0; 256]).is_err());
    }
    for mode in Mode::ALL {
        assert!(!mode.accepts(&[255; WINDOW]));
    }
}
