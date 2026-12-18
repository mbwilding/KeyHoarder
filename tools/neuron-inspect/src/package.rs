use crate::{APP, RF, Result, decode, elf, sha256_hex};
use ihex::Record;

const RELEASE_HASH: &str = "786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678";
const RADIO_HASH: &str = "1a9b8c07926a14e1cec39ec3fff27792c893f36adb46f2675b9692b9d1d44171";

fn pinned(text: &str, expected: &str, limit: usize) -> Result<Vec<u8>> {
    if sha256_hex(text.as_bytes()) != expected {
        return Err("file SHA256 differs from pinned 2.6.0 input".into());
    }
    decode(text, limit)
}

fn combine(radio: &[u8], app: &[u8]) -> Result<Vec<u8>> {
    if radio.is_empty() || radio.len() > APP - RF || app.is_empty() || app.len() > elf::LIMIT - APP
    {
        return Err("component outside reserved slot".into());
    }
    let mut combined = radio.to_vec();
    combined.resize(APP - RF, 0xff);
    combined.extend_from_slice(app);
    Ok(combined)
}

fn hex(image: &[u8]) -> Result<String> {
    let mut records = Vec::new();
    for (index, bytes) in image.chunks(16).enumerate() {
        let addr = RF + index * 16;
        let offset = addr as u16;
        if index == 0 || offset == 0 {
            records.push(Record::ExtendedLinearAddress((addr >> 16) as u16));
        }
        records.push(Record::Data {
            offset,
            value: bytes.to_vec(),
        });
    }
    records.push(Record::EndOfFile);
    Ok(ihex::create_object_file_representation(&records)?)
}

pub fn build_image(release: &str, rf: &str, candidate: Option<&[u8]>) -> Result<Vec<u8>> {
    Ok(checked(release, rf, candidate)?.0)
}

fn checked(release: &str, rf: &str, candidate: Option<&[u8]>) -> Result<(Vec<u8>, usize)> {
    let stock = pinned(release, RELEASE_HASH, elf::LIMIT)?;
    let radio = pinned(rf, RADIO_HASH, APP)?;
    crate::radio::verify(&radio)?;
    let app = stock.get(APP - RF..).ok_or("missing stock application")?;
    let rebuilt = combine(&radio, app)?;
    if decode(&hex(&rebuilt)?, elf::LIMIT)? != stock {
        return Err("reconstructed stock package differs".into());
    }
    println!(
        "Both pinned hashes match. Rebuilt {} stock bytes from RF, padding and extracted application.",
        stock.len()
    );
    let Some(candidate) = candidate else {
        return Ok((rebuilt, RF + stock.len()));
    };
    let image = elf::inspect(candidate)?;
    let combined = combine(&radio, &image)?;
    let decoded = decode(&hex(&combined)?, elf::LIMIT)?;
    if decoded != combined || decoded[..APP - RF] != stock[..APP - RF] {
        return Err("candidate round trip or RF prefix mismatch".into());
    }
    println!("Application SHA256 {}", sha256_hex(&image));
    println!(
        "Simulated combined bytes {RF:#07x}..{:#07x}, SHA256 {}",
        RF + combined.len(),
        sha256_hex(&combined)
    );
    Ok((combined, RF + stock.len()))
}

pub fn verify(release: &str, rf: &str, candidate: &[u8]) -> Result<()> {
    let (combined, stock_end) = checked(release, rf, Some(candidate))?;
    crate::layout::compare_updates(stock_end, RF + combined.len());
    println!("No file generated. Trial blocked pending installed erase and recovery evidence.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the official Defy 2.6.0 Neuron and half images"]
    fn lighting_mode_ids_in_both_releases() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../official/Firmware-release/Defy/Wireless Neuron/2.6.0");
        let stock = std::fs::read_to_string(dir.join("Wireless_neuron.hex")).unwrap();
        let neuron = pinned(&stock, RELEASE_HASH, elf::LIMIT).unwrap();
        let led_map: Vec<u8> = (0..=68)
            .chain(35..=87)
            .chain(123..=175)
            .chain([0xff, 0, 0])
            .collect();
        let start = 0x512fa - RF;
        assert_eq!(neuron[start..start + 178], led_map);
        let half = std::fs::read(dir.join("keyscanner.bin")).unwrap();
        assert_eq!(
            sha256_hex(&half),
            "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d"
        );
        for (name, address, offset) in [
            ("Layer", 0x402b8, 0xe58c),
            ("RainbowWave", 0x40418, 0xe568),
            ("Rainbow", 0x4040c, 0xe550),
            ("Stalker", 0x3ecc0, 0xe580),
            ("SolidColor", 0x3ecbc, 0xe574),
            ("BatteryStatus", 0x3ecb8, 0xe59c),
            ("BluetoothPairing", 0x40338, 0xe5b0),
        ] {
            let mut crc = !0u32;
            for byte in format!("LedModeSerializable_{name}").bytes() {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb88320 } else { 0 };
                }
            }
            let id = (!crc).to_le_bytes();
            assert_eq!(neuron[address - RF..address - RF + 4], id, "{name}");
            assert_eq!(half[offset..offset + 4], id, "{name}");
        }
    }

    #[test]
    fn pads_only_between_images_and_round_trips_across_banks() {
        let radio = [0x12, 0x34];
        let app = vec![0xab; 0x12001];
        let image = combine(&radio, &app).unwrap();
        assert_eq!(&image[..radio.len()], &radio);
        assert!(image[radio.len()..APP - RF].iter().all(|b| *b == 0xff));
        assert_eq!(&image[APP - RF..], app);
        assert_eq!(decode(&hex(&image).unwrap(), elf::LIMIT).unwrap(), image);
    }

    #[test]
    fn rejects_changed_inputs_and_out_of_bounds_components() {
        assert!(pinned(":00000001FF", RADIO_HASH, APP).is_err());
        assert!(combine(&vec![0; APP - RF + 1], &[1]).is_err());
        assert!(combine(&[1], &vec![0; elf::LIMIT - APP + 1]).is_err());
        assert!(combine(&[], &[1]).is_err());
        assert!(combine(&[1], &[]).is_err());
    }
}
