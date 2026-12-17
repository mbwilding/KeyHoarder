use crate::{APP, RF, Result, decode, elf};
use ihex::Record;
use sha2::{Digest, Sha256};

const RELEASE_HASH: &str = "786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678";
const RADIO_HASH: &str = "1a9b8c07926a14e1cec39ec3fff27792c893f36adb46f2675b9692b9d1d44171";

fn pinned(text: &str, expected: &str, limit: usize) -> Result<Vec<u8>> {
    if format!("{:x}", Sha256::digest(text.as_bytes())) != expected {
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
    let stock = pinned(release, RELEASE_HASH, elf::LIMIT)?;
    let radio = pinned(rf, RADIO_HASH, APP)?;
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
        return Ok(rebuilt);
    };
    let image = elf::inspect(candidate)?;
    let combined = combine(&radio, &image)?;
    let decoded = decode(&hex(&combined)?, elf::LIMIT)?;
    if decoded != combined || decoded[..APP - RF] != stock[..APP - RF] {
        return Err("candidate round trip or RF prefix mismatch".into());
    }
    println!("Application SHA256 {:x}", Sha256::digest(&image));
    println!(
        "Simulated combined bytes {RF:#07x}..{:#07x}, SHA256 {:x}",
        RF + combined.len(),
        Sha256::digest(&combined)
    );
    Ok(combined)
}

pub fn verify(release: &str, rf: &str, candidate: &[u8]) -> Result<()> {
    build_image(release, rf, Some(candidate))?;
    println!("No file generated. Trial blocked pending installed erase and recovery evidence.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
