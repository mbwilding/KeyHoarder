#![forbid(unsafe_code)]

pub mod bootloader;
mod elf;
pub mod layout;
mod package;
mod radio;
#[cfg(feature = "recovery")]
#[path = "recovery/replay.rs"]
pub mod replay;
pub use elf::LIMIT;
use ihex::Record;
pub use package::build_image;
use sha2::{Digest, Sha256};
use std::{env, error::Error, fs};

pub const RF: usize = 0x27000;
pub const APP: usize = 0x2e000;
const RELEASE_END_LIMIT: usize = 0x72000;
pub const FLASH_SIZE: usize = 512 * 1024;
pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < table.len() {
            let mut value = i as u32;
            let mut bit = 0;
            while bit < 8 {
                value = (value >> 1) ^ if value & 1 != 0 { 0xedb8_8320 } else { 0 };
                bit += 1;
            }
            table[i] = value;
            i += 1;
        }
        table
    };
    !data.iter().fold(u32::MAX, |crc, &byte| {
        (crc >> 8) ^ TABLE[usize::from(crc as u8 ^ byte)]
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn decode(text: &str, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut base = 0;
    let mut eof = false;
    for line in text.lines() {
        if eof {
            return Err("unexpected record after EOF".into());
        }
        match Record::from_record_string(line)? {
            Record::ExtendedSegmentAddress(addr) => base = usize::from(addr) << 4,
            Record::ExtendedLinearAddress(addr) => base = usize::from(addr) << 16,
            Record::StartSegmentAddress { .. } | Record::StartLinearAddress(_) => {}
            Record::Data { offset, value } => {
                let addr = base + usize::from(offset);
                if addr != RF + bytes.len() || addr > limit || value.len() > limit - addr {
                    return Err(format!("non-contiguous or out of range data at {addr:#x}").into());
                }
                bytes.extend(value);
            }
            Record::EndOfFile => eof = true,
        }
    }
    if !eof || bytes.is_empty() {
        return Err("empty or incomplete HEX file".into());
    }
    Ok(bytes)
}

fn check_vectors(bytes: &[u8], origin: usize, stack: u32) -> Result<()> {
    let vectors = bytes.first_chunk::<8>().ok_or("missing vectors")?;
    let sp = u32::from_le_bytes(vectors[..4].try_into()?);
    let reset = u32::from_le_bytes(vectors[4..].try_into()?) as usize;
    if sp != stack || reset & 1 == 0 || !(origin..origin + bytes.len()).contains(&(reset & !1)) {
        return Err(format!("unexpected vectors at {origin:#x}").into());
    }
    println!("Vectors at {origin:#07x}   SP {sp:#010x}   reset {reset:#07x}");
    Ok(())
}

fn compare_flash(image: &[u8], flash: &[u8]) -> Result<()> {
    if flash.len() != FLASH_SIZE || image.len() > FLASH_SIZE - RF {
        return Err("expected a 512 KiB flash dump starting at address zero".into());
    }
    if let Some(i) = image.iter().zip(&flash[RF..]).position(|(a, b)| a != b) {
        return Err(format!("first difference at {:#x}", RF + i).into());
    }
    Ok(())
}

fn storage_start(flash: &[u8]) -> Result<Option<usize>> {
    let pointer = flash
        .get(0xff8..0xffc)
        .ok_or("missing MBR bootloader pointer")?;
    Ok(
        layout::resolve(u32::from_le_bytes(pointer.try_into()?), None)?
            .map(|base| base - 5 * layout::PAGE),
    )
}

fn check_hid(app: &[u8]) -> Result<()> {
    let descriptor = include_bytes!("../../../fixtures/defy-usb/report_descriptor.bin");
    let (common, raw_usb) = descriptor.split_at(200);
    for fragment in [common, raw_usb] {
        let offset = app
            .windows(fragment.len())
            .position(|w| w == fragment)
            .ok_or("missing USB HID descriptor fragment")?;
        println!(
            "Matched {} HID descriptor bytes at {:#07x}",
            fragment.len(),
            APP + offset
        );
    }
    Ok(())
}

pub fn inspect() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let [flag, path] = args.as_slice()
        && flag == "--bootloader"
    {
        return bootloader::inspect(&fs::read_to_string(path)?);
    }
    if let [flag, mbr, rest @ ..] = args.as_slice()
        && flag == "--layout"
        && rest.len() <= 1
    {
        layout::report(mbr.as_ref(), rest.first().map(AsRef::as_ref))?;
        return Ok(());
    }
    if let [flag, release, rf, elf] = args.as_slice()
        && flag == "--verify"
    {
        return package::verify(
            &fs::read_to_string(release)?,
            &fs::read_to_string(rf)?,
            &fs::read(elf)?,
        );
    }
    if let [flag, path] = args.as_slice()
        && flag == "--elf"
    {
        let image = elf::inspect(&fs::read(path)?)?;
        println!("Application SHA256 {}", sha256_hex(&image));
        println!("Offline layout only. Installed bootloader and erase range unknown.");
        return Ok(());
    }
    if !(2..=3).contains(&args.len()) || args[0].to_string_lossy().starts_with("--") {
        return Err(
            "usage: cargo inspect-neuron <release.hex> <rf_host_device.hex> [flash.bin] or --bootloader <n2.hex> or --layout <mbr-word.bin> [uicr-word.bin] or --elf <application.elf> or --verify <release.hex> <radio.hex> <application.elf>".into(),
        );
    }
    let image = decode(&fs::read_to_string(&args[0])?, RELEASE_END_LIMIT)?;
    let radio = decode(&fs::read_to_string(&args[1])?, APP)?;
    let (prefix, app) = image
        .split_at_checked(APP - RF)
        .ok_or("missing application")?;
    if !prefix.starts_with(&radio) || prefix[radio.len()..].iter().any(|&b| b != 0xff) {
        return Err("RF component or padding differs".into());
    }
    println!(
        "Release {RF:#07x}..{:#07x} ({} bytes)",
        RF + image.len(),
        image.len()
    );
    println!(
        "Matched {} RF bytes and {} padding bytes",
        radio.len(),
        prefix.len() - radio.len()
    );
    check_vectors(&radio, RF, 0x20009400)?;
    check_vectors(app, APP, 0x20020000)?;
    check_hid(app)?;
    if let Some(path) = args.get(2) {
        let flash = fs::read(path)?;
        compare_flash(&image, &flash)?;
        println!("All release bytes match the supplied flash dump");
        if let Some(start) = storage_start(&flash)? {
            println!("Tagged five page storage model starts at {start:#07x} from MBR pointer");
            if start < RELEASE_END_LIMIT {
                return Err("sized updater erase to 0x72000 would overlap modelled storage".into());
            }
            println!("Installed bootloader erase behaviour still requires verification");
        } else {
            println!(
                "MBR pointer erased. UICR.NRFFW[0] lies outside the flash dump. Layout unresolved."
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEGMENT: &str = ":020000022000DC";
    const LINEAR: &str = ":020000040002F8";
    const DATA: &str = ":1070000000940020F58702009F850200A7850200FA";
    const EOF: &str = ":00000001FF";

    #[test]
    fn sha256_is_padded_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn both_address_formats_resolve_to_radio_start() {
        let expected = [
            0, 0x94, 0, 0x20, 0xf5, 0x87, 2, 0, 0x9f, 0x85, 2, 0, 0xa7, 0x85, 2, 0,
        ];
        for header in [SEGMENT, LINEAR] {
            let hex = format!("{header}\r\n{DATA}\r\n{EOF}\r\n");
            assert_eq!(decode(&hex, RF + 16).unwrap(), expected);
            assert!(decode(&hex, RF + 15).is_err());
        }
    }

    #[test]
    fn rejects_corruption_overlap_gaps_and_misplaced_eof() {
        let hex = format!("{LINEAR}\n{DATA}\n{EOF}");
        assert!(decode(&hex.replace("FA", "FB"), APP).is_err());
        assert!(decode(&format!("{LINEAR}\n{DATA}\n{DATA}\n{EOF}"), APP).is_err());
        assert!(decode(&format!("{LINEAR}\n:01700100008E\n{EOF}"), APP).is_err());
        assert!(decode(&format!("{LINEAR}\n{DATA}"), APP).is_err());
        assert!(decode(&format!("{hex}\n{EOF}"), APP).is_err());
    }

    #[test]
    fn vectors_require_expected_stack_and_thumb_address_inside_image() {
        let mut bytes = [0; 16];
        bytes[..4].copy_from_slice(&0x20020000_u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&0x2e009_u32.to_le_bytes());
        check_vectors(&bytes, APP, 0x20020000).unwrap();
        assert!(check_vectors(&bytes, APP, 0x20009400).is_err());
        bytes[4] = 8;
        assert!(check_vectors(&bytes, APP, 0x20020000).is_err());
        bytes[4] = 17;
        assert!(check_vectors(&bytes, APP, 0x20020000).is_err());
    }

    #[test]
    fn compares_only_the_release_range_of_a_full_dump() {
        let mut flash = vec![0xff; FLASH_SIZE];
        flash[RF..RF + 3].copy_from_slice(&[1, 2, 3]);
        compare_flash(&[1, 2, 3], &flash).unwrap();
        assert!(compare_flash(&[1, 2, 3], &flash[1..]).is_err());
        assert!(compare_flash(&[1, 2, 4], &flash).is_err());
    }

    #[test]
    fn bootloader_pointer_distinguishes_storage_layouts_and_erased_fallback() {
        let mut flash = [0xff; 4096];
        assert_eq!(storage_start(&flash).unwrap(), None);
        for (base, start) in [(0x75000_u32, 0x70000), (0x77000, 0x72000)] {
            flash[0xff8..0xffc].copy_from_slice(&base.to_le_bytes());
            assert_eq!(storage_start(&flash).unwrap(), Some(start));
        }
        for invalid in [0_u32, 0x75001, 0x80000] {
            flash[0xff8..0xffc].copy_from_slice(&invalid.to_le_bytes());
            assert!(storage_start(&flash).is_err());
        }
    }
}
