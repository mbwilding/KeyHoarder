const BASE: u32 = 0x1000_0000;
const FAMILY: u32 = 0xe48b_ff56;
const PAYLOAD: usize = 256;
const BLOCK: usize = 512;

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn boot_crc(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x04c1_1db7
            };
        }
    }
    crc
}

pub fn rp2040(image: &[u8]) -> Result<Vec<u8>, String> {
    if !(264..=0x1e0000).contains(&image.len()) || boot_crc(&image[..252]) != word(image, 252) {
        return Err("Invalid RP2040 image size or boot checksum".into());
    }
    let stack = word(image, 256);
    let reset = word(image, 260);
    if !stack.is_multiple_of(8)
        || !(0x2000_0008..=0x2004_2000).contains(&stack)
        || reset & 1 == 0
        || !(BASE + 264..BASE + image.len() as u32).contains(&reset)
    {
        return Err("Invalid RP2040 application vectors".into());
    }
    let count = image.len().div_ceil(PAYLOAD);
    let mut output = vec![0; count * BLOCK];
    for (i, (src, dst)) in image
        .chunks(PAYLOAD)
        .zip(output.as_chunks_mut::<BLOCK>().0.iter_mut())
        .enumerate()
    {
        let header = [
            0x0a32_4655,
            0x9e5d_5157,
            0x2000,
            BASE + (i * PAYLOAD) as u32,
            PAYLOAD as u32,
            i as u32,
            count as u32,
            FAMILY,
        ];
        for (bytes, value) in dst.as_chunks_mut::<4>().0.iter_mut().zip(header) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        dst[32..32 + PAYLOAD].fill(0xff);
        dst[32..32 + src.len()].copy_from_slice(src);
        dst[508..].copy_from_slice(&0x0ab1_6f30u32.to_le_bytes());
    }
    Ok(output)
}

pub fn validate(target: crate::Target, bytes: &[u8]) -> Result<(), String> {
    let (blocks, tail) = bytes.as_chunks::<BLOCK>();
    if !tail.is_empty() || bytes.is_empty() || bytes.len() > 512 * 1024 {
        return Err("Invalid UF2 length.".into());
    }
    let program: Vec<_> = blocks
        .iter()
        .flat_map(|block| &block[32..32 + PAYLOAD])
        .copied()
        .collect();
    if target.keyboard != &keyboards::DYGMA_DEFY_WIRED
        || target.keyboard.firmware.first() != Some(target.firmware)
        || target.firmware.first_install != Some(target.profile)
        || rp2040(&program)? != bytes
        || ![target.keyboard.model, target.firmware.board]
            .iter()
            .all(|id| program.windows(id.len()).any(|w| w == id.as_bytes()))
    {
        return Err("Choose the KeyHoarder UF2 for the Y-shaped Wired Neuron.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Vec<u8> {
        let mut image = vec![0x42; 777];
        let crc = boot_crc(&image[..252]);
        image[252..256].copy_from_slice(&crc.to_le_bytes());
        image[256..260].copy_from_slice(&0x20042000u32.to_le_bytes());
        image[260..264].copy_from_slice(&(BASE + 0x201).to_le_bytes());
        image
    }

    #[test]
    fn blocks_round_trip_and_pad_only_the_last_page() {
        assert_eq!(boot_crc(b"123456789"), 0x0376_e6e7);
        let image = example();
        let bytes = rp2040(&image).unwrap();
        let mut rebuilt = Vec::new();
        for (n, block) in bytes.as_chunks::<512>().0.iter().enumerate() {
            assert_eq!(word(block, 8), 0x2000);
            assert_eq!(word(block, 12), BASE + n as u32 * 256);
            assert_eq!(word(block, 16), 256);
            assert_eq!(word(block, 20), n as u32);
            assert_eq!(word(block, 24), 4);
            assert_eq!(word(block, 28), FAMILY);
            assert_eq!(word(block, 508), 0x0ab16f30);
            rebuilt.extend_from_slice(&block[32..288]);
        }
        assert_eq!(rebuilt.len(), 1024);
        assert_eq!(rebuilt[..777], image);
        assert!(rebuilt[777..].iter().all(|&b| b == 0xff));
    }

    #[test]
    fn reject_wrong_boot_vectors_and_settings_overlap() {
        assert!(rp2040(&[0; 32]).is_err());
        for offset in [0, 252, 256, 260, 263] {
            let mut image = example();
            image[offset] ^= 1;
            assert!(rp2040(&image).is_err());
        }
        let mut image = example();
        image.resize(0x1e0001, 0);
        assert!(rp2040(&image).is_err());
    }
}
