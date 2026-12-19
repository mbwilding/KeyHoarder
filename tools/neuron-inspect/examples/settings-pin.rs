use defy_core::focus::{Focus, image};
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
        for bytes in [upload, acks, queries, replies] {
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
