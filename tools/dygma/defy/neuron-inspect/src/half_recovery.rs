mod half_port;
mod paged_recovery;

use dygma_half_loader::rescue::{Mode, Side, client::Plan, product};
use neuron_inspect::{Result, sha256_hex};
use std::{env, fs, time::Duration};

const USAGE: &str = "half-recovery --check-SIDE stock.bin [--connect]
half-recovery --restore-SIDE stock.bin [--write-SIDE <backup-sha256>]
half-recovery --keys-SIDE stock.bin defy-keys-lab.bin [--write-SIDE <keys-sha256>]
half-recovery --key-leds-SIDE stock.bin defy-wired-lab.bin [--write-SIDE <leds-sha256>]
half-recovery --underglow-SIDE stock.bin defy-strip-lab.bin [--write-SIDE <strip-sha256>]
half-recovery --bright-SIDE stock.bin defy-bright-lab.bin [--write-SIDE <bright-sha256>]
half-recovery --previous-SIDE stock.bin defy-keys-verified.bin [--write-SIDE <previous-sha256>]
half-recovery --paged-SIDE folder battery|mixed|dock
half-recovery --paged-SIDE folder dock [--write-SIDE <full image sha256>]
half-recovery --paged-SIDE folder wired|stock [--write-SIDE <restored-sha256>]
half-recovery --paged-SIDE folder wired|stock --check
Replace SIDE with left or right. Without --check, --connect or --write-SIDE, validate local files only.";

fn operation(flag: &str) -> Result<(Side, Mode)> {
    let (op, side) = flag.rsplit_once('-').ok_or(USAGE)?;
    let side = match side {
        "left" => Side::Left,
        "right" => Side::Right,
        _ => return Err(USAGE.into()),
    };
    let mode = match op {
        "--check" => Mode::Check,
        "--restore" => Mode::Stock,
        "--keys" => Mode::Keys,
        "--key-leds" => Mode::KeyLeds,
        "--underglow" => Mode::Underglow,
        "--bright" => Mode::Bright,
        "--previous" => Mode::Previous,
        _ => return Err(USAGE.into()),
    };
    Ok((side, mode))
}

fn live(side: Side, mode: Mode, rest: &[&str], digest: &str) -> Result<bool> {
    let write = match side {
        Side::Left => "--write-left",
        Side::Right => "--write-right",
    };
    match (mode, rest) {
        (_, []) => Ok(false),
        (Mode::Check, ["--connect"]) => Ok(true),
        (_, [flag, hash]) if mode != Mode::Check && *flag == write && *hash == digest => Ok(true),
        _ => Err(USAGE.into()),
    }
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let [flag, backup, rest @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    if matches!(*flag, "--paged-left" | "--paged-right") {
        return paged_recovery::run(flag, backup, rest);
    }
    let (side, mode) = operation(flag)?;
    let (keys, rest) = match (mode, rest) {
        (Mode::Stock | Mode::Check, _) => (None, rest),
        (_, [keys, rest @ ..]) => (Some(keys), rest),
        _ => return Err(USAGE.into()),
    };
    let stock = fs::read(backup)?;
    let trial = keys.map(fs::read).transpose()?;
    let plan = Plan::new(side, &stock, mode, trial.as_deref())?;
    let digest = sha256_hex(trial.as_ref().unwrap_or(&stock));
    println!("{side:?} scanner, {mode:?}, input SHA256 {digest}");
    if mode == Mode::KeyLeds {
        eprintln!("{side:?} key LEDs only. Global current register 12. Keep battery switches off.");
    }
    if mode == Mode::Underglow {
        eprintln!(
            "{side:?} key LEDs and underglow. Key current register 12, strip cap 4 of 255. Keep battery switches off."
        );
    }
    if mode == Mode::Bright {
        eprintln!(
            "{side:?} wired stock brightness. Maximum PWM 204 for keys and 127 for strips. Keep battery switches off."
        );
    }
    if trial.is_some() {
        eprintln!("Experimental wired scanner. Keep a stock backup available for recovery.");
    }
    if mode != Mode::Check {
        println!("Erase and write only 0x5000..0x9000. Keep USB and both halves connected.");
    }
    if !live(side, mode, rest, &digest)? {
        println!("Offline preview. No USB access.");
        return Ok(());
    }
    println!("Waiting for the temporary Neuron recovery interface");
    let mut port = half_port::wait(product(side), Duration::from_secs(15))?;
    let installed = plan.run(&mut port).map_err(|e| {
        format!(
            "{side:?} verification incomplete ({e}). Check the scanner before any further action."
        )
    })?;
    println!("{side:?} {installed:?} verified across all 221184 bytes. Reset released.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_exact_write_confirmation_enables_a_write() {
        for (side, name, other) in [
            (Side::Left, "left", "right"),
            (Side::Right, "right", "left"),
        ] {
            let flag = format!("--write-{name}");
            for (mode, op) in [
                (Mode::Stock, "restore"),
                (Mode::Keys, "keys"),
                (Mode::Previous, "previous"),
                (Mode::KeyLeds, "key-leds"),
                (Mode::Underglow, "underglow"),
                (Mode::Bright, "bright"),
            ] {
                assert_eq!(operation(&format!("--{op}-{name}")).unwrap(), (side, mode));
                assert!(!live(side, mode, &[], "abc").unwrap());
                assert!(live(side, mode, &["--connect"], "abc").is_err());
                assert!(live(side, mode, &[&flag, "abd"], "abc").is_err());
                assert!(live(side, mode, &[&format!("--write-{other}"), "abc"], "abc").is_err());
                assert!(live(side, mode, &[&flag, "abc"], "abc").unwrap());
            }
            assert!(live(side, Mode::Check, &[&flag, "abc"], "abc").is_err());
            assert!(live(side, Mode::Check, &["--connect"], "abc").unwrap());
        }
        assert!(operation("--restore-both").is_err());
    }
}
