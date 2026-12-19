use super::{
    APP, Link, Plan, RF, Result, USAGE, build_image, check_start, command, crc32,
    enumeration::{Profile, Watch},
    identify, program, rehearsal, transport,
};
use std::{ffi::OsString, fs, path::Path};

const TRIAL: &str = "90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5";
const SETTINGS: &str = "b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a";
const INSTALLED: &str = "C0002e000,00017f38,0986121d#";
const STOCK: &str = "03472e7b43d94cf45d22b051f8678261b9ec0525885fd058463bf4b8c532e746";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Trial,
    Settings,
    #[cfg(test)]
    Persistence(&'static str),
    Rollback,
}

impl Mode {
    pub(super) fn digest(self) -> &'static str {
        match self {
            Self::Trial => TRIAL,
            Self::Settings => SETTINGS,
            #[cfg(test)]
            Self::Persistence(digest) => digest,
            Self::Rollback => STOCK,
        }
    }
}

struct Args<'a> {
    mode: Mode,
    release: &'a Path,
    radio: &'a Path,
    elf: Option<&'a Path>,
    write: Option<(&'a str, &'a str)>,
}

fn parse(args: &[OsString]) -> Result<Args<'_>> {
    let [flag, release, radio, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    let (mode, elf, tail) = match (flag.to_str(), tail) {
        (Some("--guarded-trial"), [elf, rest @ ..]) => (Mode::Trial, Some(Path::new(elf)), rest),
        (Some("--guarded-settings"), [elf, rest @ ..]) => {
            (Mode::Settings, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-rollback"), rest) => (Mode::Rollback, None, rest),
        _ => return Err(USAGE.into()),
    };
    for file in [Path::new(release), Path::new(radio)]
        .into_iter()
        .chain(elf)
    {
        if file.as_os_str().is_empty() || file.to_string_lossy().starts_with('-') {
            return Err(USAGE.into());
        }
    }
    let write = match tail {
        [] => None,
        [flag, path, hash]
            if flag == "--write"
                && hash == mode.digest()
                && !path.is_empty()
                && !path.to_string_lossy().starts_with('-') =>
        {
            Some((path.to_str().ok_or(USAGE)?, hash.to_str().ok_or(USAGE)?))
        }
        _ => {
            return Err(
                "expected --write, bootloader port and exact reviewed application SHA256".into(),
            );
        }
    };
    Ok(Args {
        mode,
        release: release.as_ref(),
        radio: radio.as_ref(),
        elf,
        write,
    })
}

pub(super) struct Guard<'a> {
    mode: Mode,
    stock: Plan<'a>,
    rf: String,
}

impl<'a> Guard<'a> {
    pub(super) fn new(mode: Mode, stock: &'a [u8]) -> Result<Self> {
        let (prefix, app) = stock
            .split_at_checked(APP - RF)
            .ok_or("missing RF prefix")?;
        let stock = Plan::new(APP, app)?;
        if stock.digest() != STOCK {
            return Err("stock rollback image mismatch".into());
        }
        Ok(Self {
            mode,
            stock,
            rf: format!("C{RF:08x},{:08x},{:08x}#", prefix.len(), crc32(prefix)),
        })
    }

    pub(super) fn preflight(&self, port: &mut (impl Link + ?Sized)) -> Result<()> {
        if !identify::compare(port)?.matches_historical_layout() {
            return Err("historical N2 code and MBR pointer did not both match".into());
        }
        command(port, &self.rf, 2).map_err(|e| format!("RF prefix not confirmed ({e})"))?;
        match self.mode {
            Mode::Trial => command(port, &self.stock.crc_request(), 2)
                .map_err(|e| format!("stock application not confirmed ({e})"))?,
            Mode::Settings => command(port, INSTALLED, 2)
                .map_err(|e| format!("installed Rust RC application not confirmed ({e})"))?,
            #[cfg(test)]
            Mode::Persistence(_) => command(port, "C0002e000,000183b0,0c985ff7#", 2)
                .map_err(|e| format!("fourth trial application not confirmed ({e})"))?,
            Mode::Rollback => (),
        }
        Ok(())
    }

    fn validate(&self, plan: &Plan<'_>, digest: &str) -> Result<()> {
        if plan.start != APP || digest != self.mode.digest() {
            return Err("expected the reviewed application only".into());
        }
        plan.authorise(digest, 0x77000)
    }

    pub(super) fn execute(
        &self,
        port: &mut (impl Link + ?Sized),
        plan: &Plan<'_>,
        digest: &str,
        same_device: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.validate(plan, digest)?;
        self.preflight(port)
            .and_then(|()| same_device())
            .map_err(|e| format!("Guard failed before erase. {e}"))?;
        program(port, plan)
    }
}

fn check_args(args: &[OsString]) -> Result<(&Path, &Path, Option<&str>)> {
    let [flag, release, radio, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    if flag != "--check-stock-crc"
        || [release, radio]
            .iter()
            .any(|f| f.is_empty() || f.to_string_lossy().starts_with('-'))
    {
        return Err(USAGE.into());
    }
    let path = match tail {
        [] => None,
        [flag, path]
            if flag == "--port" && !path.is_empty() && !path.to_string_lossy().starts_with('-') =>
        {
            Some(path.to_str().ok_or(USAGE)?)
        }
        _ => return Err(USAGE.into()),
    };
    Ok((release.as_ref(), radio.as_ref(), path))
}

pub fn check_stock(args: &[OsString]) -> Result<()> {
    let (release, radio, path) = check_args(args)?;
    let stock = build_image(
        &fs::read_to_string(release)?,
        &fs::read_to_string(radio)?,
        None,
    )?;
    let guard = Guard::new(Mode::Trial, &stock)?;
    println!(
        "Six CRC comparisons only. Historical N2, three MBR values, RF {} and stock {}.",
        guard.rf,
        guard.stock.crc_request()
    );
    let Some(path) = path else {
        println!("Offline preview. No device access.");
        return Ok(());
    };
    let watch = Watch::guarded(path)?;
    let mut port = transport::open(path)?;
    if Watch::guarded(path)? != watch {
        return Err("loader changed while opening".into());
    }
    guard.preflight(port.as_mut())?;
    if Watch::guarded(path)? != watch {
        return Err("loader changed during comparisons".into());
    }
    println!(
        "Matched historical N2, unique 0x77000 pointer, RF prefix and stock 2.6.0 application. No erase, upload or start sent."
    );
    Ok(())
}

pub fn run(args: &[OsString]) -> Result<()> {
    let args = parse(args)?;
    let release = fs::read_to_string(args.release)?;
    let radio = fs::read_to_string(args.radio)?;
    let stock = build_image(&release, &radio, None)?;
    let guard = Guard::new(args.mode, &stock)?;
    let candidate;
    let plan = if let Some(path) = args.elf {
        candidate = build_image(&release, &radio, Some(&fs::read(path)?))?;
        Plan::new(APP, &candidate[APP - RF..])?
    } else {
        Plan::new(APP, guard.stock.data)?
    };
    guard.validate(&plan, args.mode.digest())?;
    println!(
        "Application only. Erase {APP:#07x}..{:#07x}, {} payload bytes, SHA256 {}, CRC32 {:08x}.",
        plan.erase_end,
        plan.data.len(),
        plan.digest(),
        plan.crc
    );
    println!("Require historical N2 at 0x77000, matching MBR pointer and RF prefix CRC32.");
    if args.mode != Mode::Rollback {
        if args.mode == Mode::Settings {
            println!("Also require installed Rust RC application CRC32 via {INSTALLED}.");
        } else {
            println!("Also require stock 2.6.0 application CRC32.");
        }
        rehearsal::rollback(&stock, &plan)?;
    }
    rehearsal::rehearse(&plan)?;
    let Some((path, digest)) = args.write else {
        println!("Offline preview. No USB checks or writes performed.");
        return Ok(());
    };
    let watch = Watch::guarded(path)?;
    let same_device = || {
        if Watch::guarded(path)? != watch {
            return Err("bootloader connection changed".into());
        }
        Ok(())
    };
    let mut port = transport::open(path)?;
    same_device()?;
    let result = guard.execute(port.as_mut(), &plan, digest, same_device);
    drop(port);
    let profile = if args.mode != Mode::Rollback {
        Profile::Embassy
    } else {
        Profile::Stock
    };
    check_start(result, || watch.report(profile))?;
    println!("Application CRC32 and start acknowledged. Boot remains unverified.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_only_rejects_write_and_mixed_modes() {
        let args = |line: &str| {
            line.split_whitespace()
                .map(OsString::from)
                .collect::<Vec<_>>()
        };
        for suffix in [
            "--port",
            "--write tty hash",
            "--port tty --write tty hash",
            "--port --guarded-trial",
            "--combined",
            "--enter-bootloader stock",
            "--restore file",
            "--port tty --port tty",
        ] {
            assert!(
                check_args(&args(&format!("--check-stock-crc release radio {suffix}"))).is_err()
            );
        }
        assert!(
            check_args(&args("--check-stock-crc release radio"))
                .unwrap()
                .2
                .is_none()
        );
        assert_eq!(
            check_args(&args("--check-stock-crc release radio --port tty"))
                .unwrap()
                .2,
            Some("tty")
        );
    }

    #[test]
    fn no_options_in_place_of_input_files() {
        for line in [
            "--guarded-trial release radio --combined",
            "--guarded-trial release radio --write",
            "--guarded-rollback release --identify-crc",
        ] {
            let args = line
                .split_whitespace()
                .map(OsString::from)
                .collect::<Vec<_>>();
            assert!(parse(&args).is_err());
        }
    }

    #[test]
    fn write_requires_the_matching_direction_and_digest() {
        for (prefix, digest, other) in [
            ("--guarded-trial release radio candidate", TRIAL, STOCK),
            (
                "--guarded-settings release radio candidate",
                SETTINGS,
                TRIAL,
            ),
            ("--guarded-rollback release radio", STOCK, TRIAL),
        ] {
            let args = |suffix: &str| {
                format!("{prefix} {suffix}")
                    .split_whitespace()
                    .map(OsString::from)
                    .collect::<Vec<_>>()
            };
            assert!(parse(&args("")).unwrap().write.is_none());
            assert!(
                parse(&args(&format!("--write /dev/ttyACM1 {digest}")))
                    .unwrap()
                    .write
                    .is_some()
            );
            for suffix in [
                "--write",
                "--write /dev/ttyACM1",
                &format!("--write --port {digest}"),
                "--combined",
                "--identify-crc",
                "--write tty hash pointer",
                "--write /dev/ttyACM0 ed0956c860e1a564ff51bc30d43bf4f76d0cac96be768a1d41a58d1558a9e99c",
                "--write /dev/ttyACM0 42e8a2241d1202610dfccbc1b85d185cb017fb065fb74efc89a8fe9a0a74d8f5",
                &format!("--write /dev/ttyACM0 {other}"),
                &format!("--write /dev/ttyACM0 {digest} --combined"),
            ] {
                assert!(parse(&args(suffix)).is_err());
            }
        }
    }
}
