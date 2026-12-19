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
