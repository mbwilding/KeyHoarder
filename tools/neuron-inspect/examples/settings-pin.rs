use embedded_storage_async::nor_flash::{ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use focus_protocol::{Focus, MAX_RECORD, image};
use neuron_inspect::{Result, replay};
use std::{env, fs, io::Write};

fn private_file(path: impl AsRef<std::path::Path>) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

const PAGE: usize = 4096;
/// The two slot settings region the Neuron uses at 0x6F000, as a flat image.
const REGION: settings_store::Layout = settings_store::Layout {
    base: 0,
    slot_size: 3 * PAGE as u32,
};

struct Region(Vec<u8>);

impl ErrorType for Region {
    type Error = NorFlashErrorKind;
}

impl ReadNorFlash for Region {
    const READ_SIZE: usize = 1;
    async fn read(
        &mut self,
        offset: u32,
        bytes: &mut [u8],
    ) -> std::result::Result<(), Self::Error> {
        let at = offset as usize;
        bytes.copy_from_slice(&self.0[at..at + bytes.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        self.0.len()
    }
}

impl NorFlash for Region {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE;
    async fn erase(&mut self, from: u32, to: u32) -> std::result::Result<(), Self::Error> {
        self.0[from as usize..to as usize].fill(0xff);
        Ok(())
    }
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> std::result::Result<(), Self::Error> {
        let at = offset as usize;
        for (dst, src) in self.0[at..at + bytes.len()].iter_mut().zip(bytes) {
            *dst &= src;
        }
        Ok(())
    }
}

/// The record the firmware would save for `focus`, written into slot A of a blank region.
fn region(focus: &Focus) -> Result<Vec<u8>> {
    let mut record = vec![0; MAX_RECORD];
    let len = focus
        .model()
        .encode_record(&mut record)
        .map_err(|_| "record too large")?;
    let mut flash = Region(vec![0xff; 6 * PAGE]);
    embassy_futures::block_on(settings_store::save(
        &mut flash,
        REGION,
        None,
        &record[..len],
    ))
    .map_err(|_| "record does not fit")?;
    Ok(flash.0)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (source, dest, replay) = match args.as_slice() {
        [source, dest] => (source, dest, false),
        [flag, source, dest] if flag == "--qemu" => (source, dest, true),
        _ => return Err("expected [--qemu] <backup or --fixture> <new pin file>".into()),
    };
    let mut upload = Vec::new();
    let mut pages = [255; image::SIZE];
    if source == "--fixture" {
        let mut focus = Focus::default();
        upload.extend_from_slice(b"led.brightness 42\n");
        for &byte in &upload {
            focus.push(byte);
        }
        image::save(&mut focus, &mut pages).unwrap();
    } else {
        pages = replay::profile_image(&fs::read(source)?, &mut upload)?;
    }
    if replay {
        let mut fixture = private_file(std::path::Path::new(dest).with_extension("fixture"))?;
        fixture.write_all(&pages)?;
        let mut cold = image::restore(&pages).map_err(|_| "invalid profile")?;
        let mut queries = Vec::new();
        let mut replies = Vec::new();
        for name in image::backup_commands() {
            queries.extend_from_slice(name.as_bytes());
            queries.push(b'\n');
            for byte in name.bytes() {
                cold.push(byte);
            }
            replies.extend_from_slice(cold.push(b'\n').unwrap());
        }
        let acks = b"\r\n.\r\n".repeat(upload.iter().filter(|&&byte| byte == b'\n').count());
        let saved = region(&cold)?;
        for bytes in [upload, acks, queries, replies, saved] {
            if bytes.len() > 32768 {
                return Err("fixture too large".into());
            }
            fixture.write_all(&(bytes.len() as u32).to_le_bytes())?;
            fixture.write_all(&bytes)?;
        }
    }
    let mut file = private_file(dest)?;
    file.write_all(&image::volume::fingerprint(&pages))?;
    file.sync_all()?;
    Ok(())
}
