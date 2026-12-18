use neuron_inspect::Result;
use serde_json::Value;
use std::{collections::HashMap, io::BufRead};

#[derive(Default)]
struct Counts {
    applications: usize,
    matches: usize,
    bootloaders: usize,
    candidates: usize,
}

enum Phase {
    Application,
    Matched,
    Bootloader,
    Returning,
}

fn scan(reader: impl BufRead, serial: &str) -> Result<Counts> {
    if serial.trim().is_empty() {
        return Err("missing application identity".into());
    }
    let mut counts = Counts::default();
    let mut boot = String::new();
    let mut ports = HashMap::new();
    for line in reader.lines() {
        let row: Value = serde_json::from_str(&line?).map_err(|_| "invalid journal JSON")?;
        let Some((port, message)) = row["MESSAGE"]
            .as_str()
            .and_then(|s| s.strip_prefix("usb "))
            .and_then(|s| s.split_once(": "))
        else {
            continue;
        };
        let id = row["_BOOT_ID"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing journal boot ID")?;
        if boot != id {
            ports.clear();
            boot = id.to_owned();
        }
        if let Some(device) = message.strip_prefix("New USB device found, ") {
            let previous = ports.remove(port);
            let mut fields = device.split(", ");
            if !fields
                .next()
                .is_some_and(|v| v.eq_ignore_ascii_case("idVendor=35ef"))
            {
                continue;
            }
            let phase = match fields.next() {
                Some("idProduct=0012") => {
                    counts.applications += 1;
                    if matches!(previous, Some(Phase::Bootloader)) {
                        Phase::Returning
                    } else {
                        Phase::Application
                    }
                }
                Some("idProduct=0013") => {
                    counts.bootloaders += 1;
                    if !matches!(previous, Some(Phase::Matched)) {
                        continue;
                    }
                    Phase::Bootloader
                }
                _ => continue,
            };
            ports.insert(port.to_owned(), phase);
        } else if let Some(value) = message.strip_prefix("SerialNumber: ") {
            let value = value.trim();
            if matches!(ports.get(port), Some(Phase::Bootloader))
                && value == super::identity::N2_PLACEHOLDER
            {
                continue;
            }
            if !value.eq_ignore_ascii_case(serial) {
                ports.remove(port);
            } else if let Some(phase @ (Phase::Application | Phase::Returning)) =
                ports.get_mut(port)
            {
                counts.matches += 1;
                counts.candidates += usize::from(matches!(phase, Phase::Returning));
                *phase = Phase::Matched;
            }
        }
    }
    if boot.is_empty() {
        return Err("no kernel USB records found in journal input".into());
    }
    Ok(counts)
}

pub(super) fn audit(reader: impl BufRead, serial: &str) -> Result<()> {
    let c = scan(reader, serial)?;
    println!(
        "Application sightings: {}. Identity matches: {}. Other or unknown: {}.",
        c.applications,
        c.matches,
        c.applications - c.matches
    );
    println!(
        "Bootloader sightings: {}. Candidate cycles on one port during one boot: {}.",
        c.bootloaders, c.candidates
    );
    println!(
        "Port correlation only. Logs lack full descriptors. Missing or placeholder bootloader serials cannot identify a unit. Flash contents and recovery remain unverified."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "New USB device found, idVendor=35ef, idProduct=0012, bcdDevice= 1.00";
    const BOOT: &str = "New USB device found, idVendor=35EF, idProduct=0013";
    const SERIAL: &str = "SerialNumber: abc";

    #[test]
    fn historical_placeholder_only_counts_between_matched_applications() {
        let placeholder = "SerialNumber: 000000000000";
        for (returning, expected) in [(SERIAL, 1), (placeholder, 0), ("SerialNumber: other", 0)] {
            let c = replay(&[
                ("a", "1", APP),
                ("a", "1", SERIAL),
                ("a", "1", BOOT),
                ("a", "1", placeholder),
                ("a", "1", APP),
                ("a", "1", returning),
            ]);
            assert_eq!(c.candidates, expected);
        }
    }

    #[test]
    fn unusable_input_never_counts_as_evidence() {
        assert!(scan(&b""[..], "ABC").is_err());
        assert!(scan(&b"invalid json"[..], "ABC").is_err());
        assert!(scan(&br#"{"MESSAGE":"usb 1: SerialNumber: abc"}"#[..], "ABC").is_err());
    }

    fn replay(events: &[(&str, &str, &str)]) -> Counts {
        let mut log = Vec::new();
        for (boot, port, message) in events {
            let row =
                serde_json::json!({"_BOOT_ID":boot, "MESSAGE":format!("usb {port}: {message}")});
            serde_json::to_writer(&mut log, &row).unwrap();
            log.push(b'\n');
        }
        scan(&log[..], "ABC").unwrap()
    }

    #[test]
    fn interleaved_ports_and_duplicate_serials_do_not_inflate_matches() {
        let c = replay(&[
            ("a", "1-2", APP),
            ("a", "1-2", SERIAL),
            ("a", "1-2", SERIAL),
            ("a", "1-3", APP),
            ("a", "1-3", "SerialNumber: other"),
            ("a", "1-2", BOOT),
            ("a", "1-2", "USB disconnect, device number 2"),
            ("a", "1-2", APP),
            ("a", "1-2", SERIAL),
        ]);
        assert_eq!(
            (c.applications, c.matches, c.bootloaders, c.candidates),
            (3, 2, 1, 1)
        );
    }

    #[test]
    fn incomplete_or_ambiguous_sequences_are_not_cycles() {
        for interruption in [
            ("a", "1", "SerialNumber: other"),
            (
                "a",
                "1",
                "New USB device found, idVendor=1234, idProduct=0012",
            ),
            ("a", "1", BOOT),
            ("a", "1", APP),
            ("b", "1", APP),
        ] {
            let c = replay(&[
                ("a", "1", APP),
                ("a", "1", SERIAL),
                ("a", "1", BOOT),
                interruption,
                ("a", "1", APP),
                ("a", "1", SERIAL),
            ]);
            assert_eq!(c.candidates, 0);
        }
        let c = replay(&[
            ("a", "1", APP),
            ("a", "1", SERIAL),
            ("a", "2", BOOT),
            ("a", "1", APP),
            ("a", "1", SERIAL),
        ]);
        assert_eq!(c.candidates, 0);
    }
}
