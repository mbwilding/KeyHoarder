#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn sha256(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

pub fn stack_sizes(mut table: &[u8]) -> Result<Vec<u32>> {
    let mut frames = Vec::new();
    while !table.is_empty() {
        table = table.get(4..).ok_or("missing stack address")?;
        let mut size = 0;
        for shift in (0..35).step_by(7) {
            let (&byte, rest) = table.split_first().ok_or("truncated stack size")?;
            table = rest;
            if shift == 28 && byte > 15 {
                return Err("invalid stack size".into());
            }
            size |= u32::from(byte & 127) << shift;
            if byte < 128 {
                break;
            }
        }
        frames.push(size);
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_damaged_stack_tables() {
        for invalid in [
            &[1, 2, 3][..],
            &[0; 4],
            &[0, 0, 0, 0, 128],
            &[255; 9],
            &[0, 0, 0, 0, 128, 128, 128, 128, 16],
        ] {
            assert!(stack_sizes(invalid).is_err());
        }
        assert_eq!(stack_sizes(&[0, 0, 0, 0, 0x81, 0x02]).unwrap(), [257]);
    }
}
