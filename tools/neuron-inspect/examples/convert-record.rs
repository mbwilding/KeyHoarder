//! Converts a settings record saved before the single tap-hold engine, where the scalars were
//! section 7 with separate tap-hold and multi-action timing, into the current layout.
//!
//! `cargo run -p neuron-inspect --example convert-record -- <old record> <new record>`

use keyboard_settings::{MAX_RECORD, Model};
use std::{env, fs};

const OLD_SCALARS: u16 = 7;
const SCALARS: u16 = 11;
const OLD: [&str; 35] = [
    "chords.window",
    "chords.idleTime",
    "capsword.enabled",
    "capsword.timeout",
    "capsword.continuation",
    "autoshift.enabled",
    "autoshift.timeout",
    "qukeys.holdTimeout",
    "qukeys.overlapThreshold",
    "qukeys.minimumHoldTime",
    "qukeys.minimumPriorInterval",
    "superkeys.waitfor",
    "superkeys.timeout",
    "superkeys.repeat",
    "superkeys.holdstart",
    "superkeys.overlap",
    "led.brightness",
    "led.brightnessUG",
    "led.brightness.wireless",
    "led.brightnessUG.wireless",
    "led.fade",
    "idleleds.true_sleep",
    "idleleds.true_sleep_time",
    "idleleds.time_limit",
    "idleleds.wireless",
    "mouse.speed",
    "mouse.speedDelay",
    "mouse.accelSpeed",
    "mouse.accelDelay",
    "mouse.wheelSpeed",
    "mouse.wheelDelay",
    "mouse.speedLimit",
    "wireless.battery.savingMode",
    "wireless.rf.power",
    "wireless.rf.channelHop",
];
const RENAMED: [(&str, &str); 5] = [
    ("taphold.hold", "superkeys.holdstart"),
    ("taphold.tapWindow", "superkeys.timeout"),
    ("taphold.overlap", "qukeys.overlapThreshold"),
    ("taphold.minimumHold", "qukeys.minimumHoldTime"),
    ("taphold.priorInterval", "qukeys.minimumPriorInterval"),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [input, output] = args.as_slice() else {
        return Err("usage: convert-record <old record> <new record>".into());
    };
    let old = fs::read(input)?;
    let mut new = Vec::with_capacity(old.len());
    let mut converted = false;
    let mut at = 0;
    while at < old.len() {
        let header = old.get(at..at + 4).ok_or("truncated section header")?;
        let id = u16::from_le_bytes([header[0], header[1]]);
        let len = usize::from(u16::from_le_bytes([header[2], header[3]]));
        let padded = (len + 3) & !3;
        let data = old.get(at + 4..at + 4 + len).ok_or("truncated section")?;
        if id == SCALARS {
            return Err("this record already has the current scalars".into());
        }
        if id != OLD_SCALARS {
            new.extend_from_slice(old.get(at..at + 4 + padded).ok_or("truncated padding")?);
            at += 4 + padded;
            continue;
        }
        at += 4 + padded;
        if data.len() != OLD.len() * 2 {
            return Err(format!(
                "expected {} old scalars, found {}",
                OLD.len(),
                data.len() / 2
            )
            .into());
        }
        let value = |name: &str| {
            let index = OLD.iter().position(|old| *old == name)?;
            Some(u16::from_le_bytes([data[index * 2], data[index * 2 + 1]]))
        };
        let count = Model::scalar_count();
        new.extend_from_slice(&SCALARS.to_le_bytes());
        new.extend_from_slice(&((count * 2) as u16).to_le_bytes());
        for i in 0..count {
            let (name, min, max) = Model::scalar_info(i).ok_or("scalar without a description")?;
            let source = RENAMED
                .iter()
                .find(|(new, _)| *new == name)
                .map_or(name, |(_, old)| old);
            let word = value(source).ok_or_else(|| format!("{name} has no old value"))?;
            if !(min..=max).contains(&word) {
                return Err(format!("{name} = {word} is outside {min}..={max}").into());
            }
            println!("{name} = {word}");
            new.extend_from_slice(&word.to_le_bytes());
        }
        while new.len() % 4 != 0 {
            new.push(0);
        }
        converted = true;
    }
    if !converted {
        return Err("no old scalar section found".into());
    }

    let model = Model::decode_record(&new).map_err(|_| "the converted record does not decode")?;
    let mut check = [0; MAX_RECORD];
    let len = model
        .encode_record(&mut check)
        .map_err(|_| "the converted record does not encode")?;
    if new.len() > MAX_RECORD {
        return Err("the converted record is too long".into());
    }
    println!(
        "{} bytes in, {} bytes out, {len} bytes when saved again",
        old.len(),
        new.len()
    );
    fs::write(output, &new)?;
    Ok(())
}
