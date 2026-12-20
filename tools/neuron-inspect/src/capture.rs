use defy_half_loader::backup::{self, CHUNK, SIZE, protocol::*};
use neuron_inspect::{Result, sha256_hex};
use serialport::{SerialPort, SerialPortType};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

const STOCK: &str = "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d";

fn wait_for_capture() -> Result<Box<dyn SerialPort>> {
    let board = keyboards::DYGMA_DEFY;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(45) {
        let mut ports = serialport::available_ports()?.into_iter().filter(|port| {
            let SerialPortType::UsbPort(usb) = &port.port_type else {
                return false;
            };
            usb.vid == board.usb_vendor
                && usb.pid == board.usb_product
                && usb.product.as_deref() == Some(PRODUCT)
        });
        if let Some(port) = ports.next() {
            if ports.next().is_some() {
                return Err("Multiple capture devices found".into());
            }
            match serialport::new(port.port_name, 115200)
                .timeout(Duration::from_secs(3))
                .open()
            {
                Ok(port) => return Ok(port),
                Err(e)
                    if e.kind()
                        == serialport::ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => {}
                Err(e) => return Err(e.into()),
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("No Defy stock capture device found".into())
}

fn expect(port: &mut impl Read, expected: [u8; 8]) -> Result<()> {
    let mut reply = [0; 8];
    port.read_exact(&mut reply)?;
    if reply != expected {
        return Err("Unexpected capture response".into());
    }
    Ok(())
}

fn receive(port: &mut (impl Read + Write), reference: &[u8]) -> Result<[Vec<u8>; 2]> {
    if sha256_hex(reference) != STOCK {
        return Err("Expected the published 2.6.0 keyscanner.bin".into());
    }
    port.write_all(&HELLO)?;
    expect(port, READY)?;
    let mut captures = [vec![0; SIZE], vec![0; SIZE]];
    let result = (|| -> Result<()> {
        for (side, data) in captures.iter_mut().enumerate() {
            port.write_all(&START[side])?;
            expect(port, START[side])?;
            for (index, chunk) in data.as_chunks_mut::<CHUNK>().0.iter_mut().enumerate() {
                let request = block(side, index);
                port.write_all(&request)?;
                port.read_exact(chunk)?;
                expect(port, request)?;
            }
            backup::verify(data, reference)
                .map_err(|e| format!("Capture {} failed verification ({e:?})", side + 1))?;
        }
        expect(port, END)
    })();
    let stop = port.write_all(&STOP);
    result?;
    stop?;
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
    let [stock, output] = args.as_slice() else {
        return Err("Expected a stock keyscanner.bin and a new output directory".into());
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
    let mut port = wait_for_capture()?;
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
