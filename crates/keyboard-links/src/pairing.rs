pub const SIZE: usize = 72;
const MAGIC: &[u8; 8] = b"KHSPLIT1";

pub fn encode(key: &[u8; 32], record: &mut [u8; SIZE]) {
    record[..8].copy_from_slice(MAGIC);
    record[8..40].copy_from_slice(key);
    record[40..].copy_from_slice(&key.map(|b| !b));
}

pub fn read(record: &[u8; SIZE]) -> Option<&[u8; 32]> {
    let key: &[u8; 32] = record[8..40].try_into().ok()?;
    (record.starts_with(MAGIC)
        && key != &[0; 32]
        && key != &[255; 32]
        && record[40..] == key.map(|b| !b))
    .then_some(key)
}

#[test]
fn blank_and_partial_records_cannot_pair() {
    let mut record = [255; SIZE];
    assert!(read(&record).is_none());
    encode(&[17; 32], &mut record);
    assert_eq!(read(&record), Some(&[17; 32]));
    for i in 0..SIZE {
        record[i] ^= 1;
        assert!(read(&record).is_none());
        record[i] ^= 1;
    }
}
