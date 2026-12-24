use dygma_protocol::{Packet, Side};
use dygma_split_link::Matrix;

#[test]
fn right_hand_is_mirrored_and_releases_are_independent() {
    let mut matrix = Matrix::default();
    let (packet, _) = Packet::from_rf(&[0x44, 0x50, 10, 4, 5, 0x12, 1, 2, 0, 0, 128]).unwrap();
    let (side, rows) = packet.key_state().unwrap();
    matrix.update(side, rows);
    matrix.update(Side::Left, [1, 2, 0, 0, 128]);
    assert_eq!(matrix.rows(), [0x8001, 0x4002, 0, 0, 0x0180]);
    matrix.release(Side::Right);
    assert_eq!(matrix.rows(), [1, 2, 0, 0, 128]);
    matrix.release(Side::Left);
    assert_eq!(matrix, Matrix::default());
}

#[test]
fn reports_replace_the_previous_state() {
    let mut matrix = Matrix::default();
    matrix.update(Side::Left, [0xff; 5]);
    for _ in 0..2 {
        matrix.update(Side::Left, [0, 0, 8, 0, 0]);
        assert_eq!(matrix.rows(), [0, 0, 8, 0, 0]);
    }
}

#[cfg(feature = "rf-replay")]
#[test]
fn dock_timeout_across_clock_wrap_requires_independent_releases() {
    use dygma_protocol::{HAS_KEYS, ROWS, SLOT_SIZE};
    use dygma_split_link::dock::Dock;
    use keyboard_engine::delivery::Display;

    fn send(dock: &mut Dock, display: &mut Display, now: u32, id: u8, command: u8, payload: &[u8]) {
        let slot = Packet {
            device: id,
            command,
            payload,
            more: false,
        }
        .to_spi_slot()
        .unwrap();
        let mut data = [0; SLOT_SIZE + 2];
        data[..2].copy_from_slice(&[(SLOT_SIZE + 2) as u8, 3]);
        data[2..].copy_from_slice(&slot);
        dock.transfer(now, &[2, 1], display);
        dock.transfer(now, &data, display);
        assert_eq!(dock.dispatch(now), Some(Ok(())));
    }

    let mut dock = Dock::default();
    let mut display = Display::default();
    let start = u32::MAX - (dygma_split_link::wired::DISCONNECT_MS - 26);
    let all = [255; ROWS];
    dock.transfer(start, &[2, 2], &mut display);
    for id in [9, 10] {
        send(&mut dock, &mut display, start, id, 2, &[]);
        send(&mut dock, &mut display, start, id, HAS_KEYS, &all);
    }
    dock.tick(24);
    assert_eq!(dock.matrix().rows(), [u16::MAX; ROWS]);
    dock.tick(25);
    assert_eq!(dock.matrix().rows(), [0; ROWS]);
    dock.transfer(100, &[2, 2], &mut display);
    for id in [9, 10] {
        send(&mut dock, &mut display, 100, id, 2, &[]);
        send(&mut dock, &mut display, 100, id, HAS_KEYS, &all);
    }
    assert_eq!(dock.matrix().rows(), [0; ROWS]);
    let mut expected = [0; ROWS];
    for bit in 0..8 * ROWS {
        let now = 101 + 2 * bit as u32;
        let mut released = all;
        released[bit / 8] ^= 1 << (bit % 8);
        for id in [9, 10] {
            send(&mut dock, &mut display, now, id, HAS_KEYS, &released);
        }
        send(&mut dock, &mut display, now + 1, 9, HAS_KEYS, &all);
        assert_eq!(dock.matrix().half(Side::Right), expected);
        expected[bit / 8] |= 1 << (bit % 8);
        assert_eq!(dock.matrix().half(Side::Left), expected);
        send(&mut dock, &mut display, now + 1, 10, HAS_KEYS, &all);
        assert_eq!(dock.matrix().half(Side::Right), expected);
    }
}
