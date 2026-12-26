use crate::{APP, RELEASE_END_LIMIT, RF, Result, check_vectors, layout::PAGE, sha256_hex};
use ihex::Record;
use std::{collections::BTreeMap, ops::Range};

pub const N2_USB: [u8; 18] = [
    18, 1, 0, 2, 0, 0, 0, 64, 0xef, 0x35, 0x13, 0, 0, 1, 1, 2, 3, 1,
];

const CODE: Range<usize> = 0x77000..0x7df54;
const DIGEST: &str = "a7deab65400df52c63804c6ce1b64ebf8c2da602fff8049ab2fbbe3342930496";

#[derive(Default)]
struct Image(BTreeMap<usize, u8>);

impl Image {
    fn parse(hex: &str) -> Result<Self> {
        let mut image = Self::default();
        let mut base = 0u32;
        let mut eof = false;
        for line in hex.lines() {
            if eof {
                return Err("unexpected record after EOF".into());
            }
            match Record::from_record_string(line)? {
                Record::ExtendedSegmentAddress(v) => base = u32::from(v) << 4,
                Record::ExtendedLinearAddress(v) => base = u32::from(v) << 16,
                Record::Data { offset, value } => {
                    for (i, byte) in value.into_iter().enumerate() {
                        let addr = base
                            .checked_add(u32::from(offset) + i as u32)
                            .ok_or("HEX address overflow")?
                            as usize;
                        if image.0.insert(addr, byte).is_some() {
                            return Err(format!("overlap at {addr:#x}").into());
                        }
                    }
                }
                Record::EndOfFile => eof = true,
                Record::StartSegmentAddress { .. } | Record::StartLinearAddress(_) => {}
            }
        }
        if !eof || image.0.is_empty() {
            return Err("empty or incomplete HEX".into());
        }
        Ok(image)
    }

    fn bytes(&self, range: Range<usize>) -> Result<Vec<u8>> {
        range
            .map(|addr| {
                self.0
                    .get(&addr)
                    .copied()
                    .ok_or_else(|| format!("missing byte at {addr:#x}").into())
            })
            .collect()
    }

    fn word(&self, addr: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.bytes(addr..addr + 4)?.as_slice().try_into()?,
        ))
    }
}

fn erase(start: usize, len: Option<usize>) -> Option<Range<usize>> {
    let end = match len {
        None => CODE.start,
        Some(n) => start.checked_add(n)?,
    };
    if start < PAGE || end <= start || end > CODE.start {
        return None;
    }
    Some(start / PAGE * PAGE..end.next_multiple_of(PAGE))
}

pub fn inspect(hex: &str) -> Result<()> {
    let image = Image::parse(hex)?;
    println!("HEX file SHA256 {}", sha256_hex(hex.as_bytes()));
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for &addr in image.0.keys() {
        match ranges.last_mut() {
            Some(range) if range.end == addr => range.end += 1,
            _ => ranges.push(addr..addr + 1),
        }
    }
    for range in ranges {
        println!("HEX data {:#07x}..{:#07x}", range.start, range.end);
    }
    let base = image.word(0x10001014)?;
    let params = image.word(0x10001018)?;
    println!("UICR bootloader {base:#07x}, MBR parameters {params:#07x}");
    let code = image.bytes(CODE)?;
    let digest = sha256_hex(&code);
    if digest != DIGEST || base != CODE.start as u32 || params != 0x7e000 {
        return Err("not the reviewed N2 code and UICR pair".into());
    }
    check_vectors(&code, CODE.start, 0x20020000)?;
    println!("N2 historical code SHA256 {digest}");
    println!(
        "N2 historical code CRC32 {:08x} over {} bytes at {:#x}",
        crate::crc32(&code),
        code.len(),
        CODE.start
    );
    if image.bytes(0x7dd64..0x7dd76)? != N2_USB {
        return Err("unexpected device descriptor".into());
    }
    println!("USB 35ef:0013, bcdDevice 0100");
    if image.word(0x7b8e8)? as usize != CODE.start - PAGE
        || image.word(0x78d40)? != !(PAGE as u32 - 1)
    {
        return Err("unexpected erase geometry".into());
    }
    let replies = image.bytes(0x7d7dc..0x7d7e8)?;
    if replies != b"ACK\r\n\0ERR\r\n\0" {
        return Err("unexpected N2 response strings".into());
    }
    println!(r"Response strings ACK\r\n and ERR\r\n. The Rust flasher requires the full response.");
    for (index, command) in b"EUWCS".iter().enumerate() {
        let entry = 0x7d86c + index * 8;
        if image.word(entry)? != u32::from(*command) {
            return Err("unexpected command table".into());
        }
        println!(
            "Parser {} at {:#07x}",
            char::from(*command),
            image.word(entry + 4)? & !1
        );
    }
    for (name, start, size) in [
        ("Vendor unsized", RF, None),
        ("Vendor sized", RF, Some(RELEASE_END_LIMIT - RF)),
        ("Stock application only", APP, Some(0x52758 - APP)),
    ] {
        let pages = erase(start, size).ok_or("invalid example erase range")?;
        println!(
            "{name} model {:#07x}..{:#07x}, {} pages",
            pages.start,
            pages.end,
            pages.len() / PAGE
        );
    }
    println!("Historical model only. Installed revision and recovery remain unverified.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_records_keep_segment_and_uicr_addresses_separate() {
        let hex =
            ":0200000270008C\n:01700000008F\n:020000041000EA\n:041014000070070061\n:00000001FF";
        let image = Image::parse(hex).unwrap();
        assert_eq!(image.bytes(0x77000..0x77001).unwrap(), [0]);
        assert_eq!(image.word(0x10001014).unwrap(), 0x77000);
        assert!(image.word(0xff8).is_err());
        assert!(inspect(hex).is_err());
        assert!(
            Image::parse(&hex.replace(":01700000008F", ":01700000008F\n:01700000008F")).is_err()
        );
        assert!(Image::parse(&hex.replace("70070061", "70070060")).is_err());
    }

    #[test]
    fn historical_erase_rounds_outwards_and_stops_below_the_loader() {
        assert_eq!(erase(RF, None), Some(RF..0x77000));
        assert_eq!(erase(RF, Some(0x4b000)), Some(RF..0x72000));
        assert_eq!(erase(APP + 1, Some(PAGE)), Some(APP..APP + 2 * PAGE));
        assert_eq!(erase(0x76fff, Some(2)), None);
        assert_eq!(erase(APP, Some(usize::MAX)), None);
        assert_eq!(erase(APP, Some(0)), None);
    }
}
