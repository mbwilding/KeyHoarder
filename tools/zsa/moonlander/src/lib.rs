//! Check or install a Moonlander revision A image using dfu-util 0.11.

#![forbid(unsafe_code)]
use firmware_tools::{Result, sha256};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command,
};

const USAGE: &str = "cargo xtask flash-moonlander <backup> [--image FILE] [--install SHA256]";
const BASE: u32 = 0x08000000;
const LIMIT: usize = 0x1c000;
const FLASH: usize = 256 * 1024;
const PAGE: usize = 2048;

struct Options<'a> {
    backup: &'a str,
    image: &'a str,
    install: Option<&'a str>,
}

fn options<'a>(args: &[&'a str]) -> Result<Options<'a>> {
    let mut args = args.iter().copied();
    let mut backup = None;
    let mut image = "target/moonlander.bin";
    let mut install = None;
    let mut flags = true;
    while let Some(arg) = args.next() {
        if flags && arg == "--" {
            flags = false;
        } else if flags && arg.starts_with('-') {
            let (key, value) = match arg.split_once('=') {
                Some(pair) => pair,
                None => (
                    arg,
                    args.next().filter(|s| !s.starts_with('-')).ok_or(USAGE)?,
                ),
            };
            match key {
                "--image" => image = value,
                "--install" => install = Some(value),
                _ => return Err(USAGE.into()),
            }
        } else if backup.replace(arg).is_some() {
            return Err(USAGE.into());
        }
    }
    Ok(Options {
        backup: backup.ok_or(USAGE)?,
        image,
        install,
    })
}

fn contains(bytes: &[u8], marker: &[u8]) -> bool {
    bytes.windows(marker.len()).any(|s| s == marker)
}

fn check_image(image: &[u8]) -> Result<()> {
    if !(393..=LIMIT).contains(&image.len()) {
        return Err("Invalid Moonlander application size".into());
    }
    if image[..4] != 0x20008000u32.to_le_bytes() || image[4..8] != (BASE + 393).to_le_bytes() {
        return Err("Unexpected Moonlander stack or reset vector".into());
    }
    if !contains(image, b"ZSA Moonlander") || !contains(image, b"ZSA Technology Labs") {
        return Err("Missing Moonlander identity".into());
    }
    Ok(())
}

fn check_backup(backup: &[u8]) -> Result<()> {
    if backup.len() != FLASH {
        return Err("Expected a full 256 KiB backup".into());
    }
    let marker: Vec<_> = "Moonlander Mark I"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    if contains(backup, &marker) {
        if !contains(backup, &[0x97, 0x32, 0x69, 0x19]) {
            return Err("Expected revision A USB identity".into());
        }
    } else {
        check_image(&backup[..LIMIT])?;
    }
    Ok(())
}

fn field<'a>(line: &'a str, key: &str) -> Option<(&'a str, &'a str)> {
    line.split_once(key)?
        .1
        .split_once('"')
        .filter(|(value, _)| !value.is_empty())
}

fn loader(listing: &str) -> Result<(&str, &str)> {
    let mut flash = listing
        .lines()
        .filter(|line| line.starts_with("Found DFU:") && line.contains("alt=0,"));
    let line = flash
        .next()
        .filter(|_| flash.next().is_none())
        .filter(|line| {
            line.split_once("name=\"@Internal Flash")
                .is_some_and(|(_, rest)| {
                    rest.starts_with(char::is_whitespace)
                        && rest.trim_start().starts_with("/0x08000000/128*0002Kg\"")
                })
        })
        .ok_or("Expected one STM32 DFU loader with 128 pages of 2 KiB")?;
    let (path, rest) = field(line, "path=\"").ok_or("Cannot identify the loader")?;
    let (serial, _) = field(rest, "serial=\"").ok_or("Cannot identify the loader")?;
    Ok((path, serial))
}

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        let id = std::process::id();
        for index in 0..100 {
            let path = env::temp_dir().join(format!("keyhoarder-dfu-{id}-{index}"));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Could not create a temporary DFU directory",
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn dfu() -> Command {
    let mut command = Command::new("dfu-util");
    command.args(["-d", ",0483:df11"]);
    command
}

fn flash(
    image: &[u8],
    backup: &[u8],
    install: Option<&str>,
    mut invoke: impl FnMut(&mut Command) -> Result<String>,
) -> Result<()> {
    check_image(image)?;
    let digest = sha256(image);
    if install.is_some_and(|s| s != digest) {
        return Err("Image checksum mismatch".into());
    }
    check_backup(backup)?;
    let listing = invoke(dfu().arg("-l"))?;
    let (path, serial) = loader(&listing)?;
    let selected = || {
        let mut command = dfu();
        command.args(["-p", path, "-S", &format!(",{serial}"), "-a", "0"]);
        command
    };
    let scratch = Scratch::create()?;
    let read =
        |name: &str, invoke: &mut dyn FnMut(&mut Command) -> Result<String>| -> Result<Vec<u8>> {
            let file = scratch.0.join(name);
            invoke(
                selected()
                    .args(["-s", &format!("{BASE:#x}:{FLASH}"), "-U"])
                    .arg(&file),
            )?;
            let data = fs::read(file)?;
            if data.len() != FLASH {
                return Err("Incomplete flash read".into());
            }
            Ok(data)
        };
    if read("before.bin", &mut invoke)? != backup {
        return Err("Device contents differ from the supplied backup".into());
    }
    println!("Verified backup and {} byte image {digest}", image.len());
    io::stdout().flush()?;
    if install.is_none() {
        return Ok(());
    }
    let end = image.len().next_multiple_of(PAGE);
    let mut padded = image.to_vec();
    padded.resize(end, 0xff);
    let staged = scratch.0.join("application.bin");
    fs::write(&staged, &padded)?;
    invoke(
        selected()
            .args(["-s", &format!("{BASE:#x}"), "-D"])
            .arg(staged),
    )?;
    let after = read("after.bin", &mut invoke)?;
    if after[..end] != padded || after[end..] != backup[end..] {
        return Err("Flash verification failed. Staying in DFU.".into());
    }
    invoke(selected().args(["-s", &format!("{BASE:#x}:leave")]))?;
    Ok(())
}

pub fn run(args: &[&str]) -> Result<()> {
    if matches!(args, ["--help" | "-h"]) {
        println!("{USAGE}\nOmit --install to verify the backup and print the image checksum.");
        return Ok(());
    }
    let options = options(args)?;
    let image = fs::read(options.image)?;
    let backup = fs::read(options.backup)?;
    flash(&image, &backup, options.install, |command| {
        let output = command.output()?;
        if !output.status.success() {
            return Err(format!(
                "dfu-util failed ({})\n{}{}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(String::from_utf8(output.stdout)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "Found DFU: [0483:df11] path=\"1-2\", alt=0, name=\"@Internal Flash   /0x08000000/128*0002Kg\", serial=\"123ABC\"";

    fn image() -> Vec<u8> {
        let mut bytes = vec![0x55; PAGE + 1];
        bytes[..4].copy_from_slice(&0x20008000u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&(BASE + 393).to_le_bytes());
        bytes[16..30].copy_from_slice(b"ZSA Moonlander");
        bytes[32..51].copy_from_slice(b"ZSA Technology Labs");
        bytes
    }

    fn backup() -> Vec<u8> {
        let mut bytes = vec![0x5a; FLASH];
        for (dst, src) in bytes.chunks_mut(2).zip("Moonlander Mark I".encode_utf16()) {
            dst.copy_from_slice(&src.to_le_bytes());
        }
        bytes[64..68].copy_from_slice(&[0x97, 0x32, 0x69, 0x19]);
        bytes
    }

    #[test]
    fn checking_is_the_default_and_install_requires_a_digest() {
        let defaults = options(&["saved.bin"]).unwrap();
        assert_eq!(defaults.backup, "saved.bin");
        assert_eq!(defaults.image, "target/moonlander.bin");
        assert!(defaults.install.is_none());
        let explicit =
            options(&["--image", "custom.bin", "saved.bin", "--install", "abc"]).unwrap();
        assert_eq!(explicit.image, "custom.bin");
        assert_eq!(explicit.install, Some("abc"));
        for invalid in [
            &[][..],
            &["saved.bin", "--install"],
            &["--image", "app"],
            &["backup", "extra"],
        ] {
            assert!(options(invalid).is_err());
        }
    }

    #[test]
    fn requires_exactly_one_identifiable_flash_target() {
        let other = LIST.replace("alt=0", "alt=1");
        assert_eq!(
            loader(&format!("{other}\n{LIST}")).unwrap(),
            ("1-2", "123ABC")
        );
        for bad in [
            other,
            format!("{LIST}\n{LIST}"),
            LIST.replace("128*", "64*"),
            LIST.replace("123ABC", ""),
            LIST.replace("1-2", ""),
        ] {
            assert!(loader(&bad).is_err());
        }
    }

    #[test]
    fn invalid_inputs_stop_before_enumeration() {
        let app = image();
        let original = backup();
        let never = |_: &mut Command| -> Result<String> { panic!("unexpected DFU command") };
        assert!(flash(&app, &original, Some("wrong"), never).is_err());
        assert!(flash(&app, &original[1..], None, never).is_err());
        assert!(flash(&app[..392], &original, None, never).is_err());
        assert!(flash(&vec![0; LIMIT + 1], &original, None, never).is_err());
        for at in [0, 4, 16, 32] {
            let mut bad = app.clone();
            bad[at] ^= 1;
            assert!(flash(&bad, &original, None, never).is_err());
        }
        let mut wrong = original;
        wrong[65] ^= 1;
        assert!(flash(&app, &wrong, None, never).is_err());
        let mut installed = app;
        installed.resize(FLASH, 0xff);
        check_backup(&installed).unwrap();
        installed[4] ^= 1;
        assert!(check_backup(&installed).is_err());
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Case {
        Check,
        Install,
        Short,
        Changed,
        WriteError,
        CorruptImage,
        CorruptPadding,
        CorruptTail,
    }

    #[test]
    fn verifies_the_device_and_every_written_or_preserved_byte_before_leaving_dfu() {
        use Case::*;
        let app = image();
        let original = backup();
        let digest = sha256(&app);
        for (case, expected) in [
            (Check, 2),
            (Install, 5),
            (Short, 2),
            (Changed, 2),
            (WriteError, 3),
            (CorruptImage, 4),
            (CorruptPadding, 4),
            (CorruptTail, 4),
        ] {
            let mut calls = 0;
            let mut device = original.clone();
            let result = flash(
                &app,
                &original,
                (case != Check).then_some(&digest),
                |command| {
                    calls += 1;
                    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
                    assert_eq!(command.get_program(), "dfu-util");
                    if calls == 1 {
                        assert_eq!(args, ["-d", ",0483:df11", "-l"]);
                        return Ok(LIST.to_owned());
                    }
                    assert_eq!(
                        args[..9],
                        [
                            "-d",
                            ",0483:df11",
                            "-p",
                            "1-2",
                            "-S",
                            ",123ABC",
                            "-a",
                            "0",
                            "-s"
                        ]
                    );
                    match &args[9..] {
                        ["0x8000000:262144", "-U", file] => {
                            assert!(matches!(calls, 2 | 4));
                            match case {
                                Short => device.truncate(FLASH - 1),
                                Changed => device[100] ^= 1,
                                CorruptImage if calls == 4 => device[PAGE] ^= 1,
                                CorruptPadding if calls == 4 => device[PAGE + 1] ^= 1,
                                CorruptTail if calls == 4 => device[FLASH - 1] ^= 1,
                                _ => {}
                            }
                            fs::write(file, &device)?;
                        }
                        ["0x8000000", "-D", file] => {
                            assert_eq!(calls, 3);
                            let staged = fs::read(file)?;
                            assert_eq!(staged.len(), PAGE * 2);
                            assert_eq!(staged[..app.len()], app);
                            assert!(staged[app.len()..].iter().all(|&b| b == 0xff));
                            if case == WriteError {
                                return Err("write interrupted".into());
                            }
                            device[..staged.len()].copy_from_slice(&staged);
                        }
                        ["0x8000000:leave"] => assert_eq!((calls, case), (5, Install)),
                        _ => panic!("unknown DFU command {args:?}"),
                    }
                    Ok(String::new())
                },
            );
            assert_eq!(
                result.is_ok(),
                matches!(case, Install | Check),
                "{case:?}: {result:?}"
            );
            assert_eq!(calls, expected, "{case:?}");
        }
    }
}
