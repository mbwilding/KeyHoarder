mod half_port;
use defy_half_loader::{
    backup::{SIZE, protocol::PRODUCT},
    receiver::{self, Transfer},
};
use neuron_inspect::{Result, sha256_hex};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

const STOCK: &str = "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d";

fn receive(port: &mut (impl Read + Write), reference: &[u8]) -> Result<[Vec<u8>; 2]> {
    if sha256_hex(reference) != STOCK {
        return Err("Expected the published 2.6.0 keyscanner.bin".into());
    }
    let mut captures = [vec![0; SIZE], vec![0; SIZE]];
    receiver::receive(
        reference,
        captures.each_mut().map(Vec::as_mut_slice),
        |op| match op {
            Transfer::Write(bytes) => port.write_all(bytes),
            Transfer::Read(bytes) => port.read_exact(bytes),
        },
    )?;
    Ok(captures)
}

fn save(directory: &Path, captures: &[Vec<u8>; 2]) -> Result<()> {
    fs::create_dir(directory)?;
    for (name, data) in ["left.bin", "right.bin"].into_iter().zip(captures) {
        let path = directory.join(name);
        let mut file = fs::File::create_new(&path)?;
        file.write_all(data)?;
        file.sync_all()?;
        if fs::read(&path)? != *data {
            return Err("Backup readback mismatch".into());
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [arg] if arg == "--survey-pairing") {
        let mut port = half_port::wait(PRODUCT, Duration::from_secs(5))?;
        let report = receiver::survey(|op| match op {
            Transfer::Write(bytes) => port.write_all(bytes),
            Transfer::Read(bytes) => port.read_exact(bytes),
        })?;
        for (i, side) in ["Left", "Right"].iter().enumerate() {
            let address = if report.present[i] {
                "present"
            } else {
                "absent"
            };
            let tail = if report.blank_tail[i] {
                "blank"
            } else {
                "occupied"
            };
            let comparison = match report.gateway_matches {
                None => "Neuron comparison unavailable",
                Some(matches) if matches[i] => "matches Neuron",
                Some(_) => "does not match Neuron",
            };
            println!("{side} RF address {address}, {comparison}, remaining bytes {tail}");
        }
        if report.present == [true; 2] {
            println!(
                "Addresses {}",
                if report.same_address {
                    "match"
                } else {
                    "differ"
                }
            );
        }
        return Ok(());
    }
    let [stock, output] = args.as_slice() else {
        return Err(
            "Expected --survey-pairing or a stock keyscanner.bin and a new output directory".into(),
        );
    };
    let directory = Path::new(output);
    if directory.try_exists()? {
        return Err("Output directory already exists".into());
    }
    let reference = fs::read(stock)?;
    if sha256_hex(&reference) != STOCK {
        return Err("Expected the published 2.6.0 keyscanner.bin".into());
    }
    println!("Waiting for the Defy stock capture diagnostic");
    let mut port = half_port::wait(PRODUCT, Duration::from_secs(3))?;
    let captures = receive(&mut port, &reference)?;
    save(directory, &captures)?;
    println!(
        "Both stock application spans verified and saved in {}",
        directory.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use defy_half_loader::backup::{CHUNK, protocol::*};
    use std::io::{self, Cursor};

    #[derive(Default)]
    struct Port {
        out: Vec<u8>,
        input: Cursor<Vec<u8>>,
    }
    impl Write for Port {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.out.write(data)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Read for Port {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let len = out.len().min(17);
            self.input.read(&mut out[..len])
        }
    }

    #[test]
    fn unknown_reference_does_not_start_capture() {
        let mut port = Port::default();
        assert!(receive(&mut port, b"unknown").is_err());
        assert!(port.out.is_empty());
    }

    #[test]
    #[ignore = "requires the published Defy 2.6.0 keyscanner.bin"]
    fn both_captures_require_exact_length_order_and_bytes() -> Result<()> {
        let reference =
            fs::read("../../official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin")?;
        let mut data = reference.clone();
        data.resize(SIZE, 255);
        let mut replies = READY.to_vec();
        let mut commands = HELLO.to_vec();
        for (side, start) in START.into_iter().enumerate() {
            commands.extend(start);
            replies.extend(start);
            for (index, chunk) in data.chunks(CHUNK).enumerate() {
                commands.extend(block(side, index));
                replies.extend(chunk);
                replies.extend(block(side, index));
            }
        }
        commands.extend(STOP);
        replies.extend(END);
        let mut port = Port {
            input: Cursor::new(replies.clone()),
            ..Port::default()
        };
        let captures = receive(&mut port, &reference)?;
        assert_eq!(captures, [data.clone(), data]);
        assert_eq!(port.out, commands);
        let directory =
            std::env::temp_dir().join(format!("half-capture-test-{}", std::process::id()));
        save(&directory, &captures)?;
        assert!(save(&directory, &captures).is_err());
        for name in ["left.bin", "right.bin"] {
            let path = directory.join(name);
            assert_eq!(fs::read(&path)?, captures[0]);
            fs::remove_file(path)?;
        }
        fs::remove_dir(directory)?;
        for index in [8, 16, 16 + CHUNK, replies.len() - 17, replies.len() - 1] {
            let mut bad = replies.clone();
            bad[index] ^= 1;
            let mut port = Port {
                input: Cursor::new(bad),
                ..Port::default()
            };
            assert!(receive(&mut port, &reference).is_err());
            assert!(port.out.ends_with(&STOP));
        }
        replies.truncate(100);
        let mut port = Port {
            input: Cursor::new(replies),
            ..Port::default()
        };
        assert!(receive(&mut port, &reference).is_err());
        assert!(port.out.ends_with(&STOP));
        Ok(())
    }
}
