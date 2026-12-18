use super::{Result, checked_entries};
use defy_core::focus::{
    Focus,
    image::{
        self,
        journal::{Journal, Progress, Session},
    },
};
use serde_json::Value;

const PAIRING: &str = "wireless.rf.syncPairing";
const VOLATILE: &str = "wireless.rf.channelHop";

struct Entry<'a> {
    name: &'static str,
    data: &'a str,
}

fn decimal(data: &str) -> Result<Vec<u16>> {
    if !data.bytes().all(|b| b.is_ascii_digit() || b == b' ') {
        return Err("expected decimal fields".into());
    }
    data.split(' ')
        .map(|token| token.parse().map_err(Into::into))
        .collect()
}

fn adapt_tables(json: &mut Value) -> Result<()> {
    for item in json
        .get_mut("backup")
        .and_then(Value::as_array_mut)
        .ok_or("missing command list")?
    {
        let Some(name @ ("palette" | "combos.map")) = item["command"].as_str() else {
            continue;
        };
        let data = item["data"].as_str().ok_or("missing table data")?.trim();
        let values = decimal(data).map_err(|_| format!("invalid decimal data for {name}"))?;
        let mut converted = Vec::new();
        match (name, values.len()) {
            ("palette", 48) => {
                if values.iter().any(|&v| v > 255) {
                    return Err("invalid RGB intensity".into());
                }
                for &[r, g, b] in values.as_chunks::<3>().0 {
                    let w = r.min(g).min(b);
                    converted.extend([r - w, g - w, b - w, w]);
                }
                println!("Interpreted 48 palette fields as 16 RGB colours and converted to RGBW.");
            }
            ("combos.map", 225) => {
                converted.push(values[0]);
                for &[a, b, c, d, layer, flags, action] in values[1..].as_chunks::<7>().0 {
                    let layer = if layer == 255 { 0 } else { layer };
                    converted.extend([a, b, c, d, 255, 255, layer, flags, action]);
                }
                println!(
                    "Interpreted 225 combo fields as four key records. Any layer becomes layer zero."
                );
            }
            ("palette", 64) | ("combos.map", 289) => continue,
            _ => return Err(format!("unexpected table length for {name}").into()),
        }
        item["data"] = Value::String(
            converted
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    Ok(())
}

fn entries(json: &Value) -> Result<Vec<Entry<'_>>> {
    let mut result = Vec::new();
    for (command, value) in checked_entries(json)? {
        if command == PAIRING {
            continue;
        }
        let name = image::backup_commands()
            .find(|&name| name == command)
            .ok_or("unsupported backup command")?;
        let data = value.trim();
        if decimal(data).is_err() {
            return Err(format!("invalid decimal data for {name}").into());
        }
        result.push(Entry { name, data });
    }
    let position = |name| {
        result
            .iter()
            .position(|entry| entry.name == name)
            .ok_or("missing required table")
    };
    let (keys, roles) = (position("keymap.custom")?, position("superkeys.map")?);
    if roles > keys {
        let entry = result.remove(roles);
        result.insert(keys, entry);
    }
    Ok(result)
}

fn command<'a>(focus: &'a mut Focus, line: &str) -> Result<&'a str> {
    for byte in line.bytes() {
        if focus.push(byte).is_some() {
            return Err("unexpected frame boundary".into());
        }
    }
    let reply = focus.push(b'\n').ok_or("missing Focus reply")?;
    std::str::from_utf8(reply)?
        .strip_suffix("\r\n.\r\n")
        .ok_or_else(|| "incomplete reply".into())
}

fn check(focus: &mut Focus, entries: &[Entry<'_>], stage: &str, cold: bool) -> Result<()> {
    for entry in entries {
        let expected = if cold && entry.name == VOLATILE {
            "0"
        } else {
            entry.data
        };
        let reply = command(focus, entry.name)?;
        let number = |value: &str| value.parse::<u16>().ok();
        if !reply
            .split_ascii_whitespace()
            .map(number)
            .eq(expected.split(' ').map(number))
        {
            return Err(format!("{stage} mismatch for {}", entry.name).into());
        }
    }
    Ok(())
}

fn apply(journal: &mut Journal, data: &[u8]) -> Result<()> {
    let mut json: Value = serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?;
    adapt_tables(&mut json)?;
    let mut entries = entries(&json)?;
    let mut session = Session::open(journal).map_err(|_| "cannot initialise replay")?;
    let supplied = entries.len();
    let mut retained = Vec::new();
    for name in image::backup_commands() {
        if !entries.iter().any(|entry| entry.name == name) {
            retained.push((name, command(session.focus(), name)?.trim().to_owned()));
        }
    }
    for entry in &entries {
        let line = format!("{} {}", entry.name, entry.data);
        if !command(session.focus(), &line)?.is_empty() {
            return Err(format!("unexpected response for {}", entry.name).into());
        }
    }
    command(session.focus(), "led.mode 0")?;
    for (name, data) in &retained {
        entries.push(Entry { name, data });
    }
    check(session.focus(), &entries, "live readback", false)?;
    session.request_reset();
    let mut ready = false;
    for _ in 0..1024 {
        match session.poll(0) {
            Progress::More => (),
            Progress::ResetReady => {
                ready = true;
                break;
            }
            _ => return Err("settings save failed".into()),
        }
    }
    if !ready || session.journal().recovering() {
        return Err("settings save incomplete".into());
    }
    let pages = journal.selected();
    let mut cold = image::restore(pages).map_err(|_| "strict cold start failed")?;
    check(&mut cold, &entries, "cold start", true)?;
    let mut first = image::boot::replay(pages).map_err(|_| "first stock startup model failed")?;
    check(&mut first.focus, &entries, "first stock startup", true)?;
    let mut second =
        image::boot::replay(&first.buffer).map_err(|_| "second stock startup model failed")?;
    check(&mut second.focus, &entries, "second stock startup", true)?;
    if first.buffer != *pages || second.buffer != first.buffer {
        return Err("stock startup changed the saved image".into());
    }
    println!(
        "Offline replay passed for {} settings through a RAM save, cold start and two modelled stock starts.",
        supplied
    );
    if entries[..supplied]
        .iter()
        .any(|entry| entry.name == VOLATILE)
    {
        println!("{VOLATILE} is volatile and resets to zero.");
    }
    let missing: Vec<_> = retained.iter().map(|(name, _)| *name).collect();
    if !missing.is_empty() {
        println!(
            "Verified unchanged settings omitted from the export. Missing {}",
            missing.join(", ")
        );
    }
    Ok(())
}

pub(super) fn run(data: &[u8], previous: Option<&[u8]>) -> Result<()> {
    let mut journal = Journal::factory();
    if let Some(previous) = previous {
        println!("Checking previous profile.");
        apply(&mut journal, previous)?;
        println!("Checking restore over previous profile.");
    }
    apply(&mut journal, data)?;
    println!("Pairing excluded. No device access, identity check or hardware restoration.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn export() -> Value {
        let mut focus = Focus::default();
        command(&mut focus, "led.brightness 41").unwrap();
        command(&mut focus, "wireless.rf.channelHop 1").unwrap();
        let backup: Vec<_> = image::backup_commands()
            .map(|name| json!({"command": name, "data":command(&mut focus, name).unwrap().trim()}))
            .collect();
        json!({"backup":backup})
    }

    fn replace(json: &mut Value, name: &str, data: &str) {
        let item = json["backup"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|item| item["command"] == name)
            .unwrap();
        item["data"] = json!(data);
    }

    fn replay(value: &Value) -> Result<()> {
        run(&serde_json::to_vec(value)?, None)
    }

    #[test]
    fn complete_and_partial_exports() {
        let mut json = export();
        assert_eq!(entries(&json).unwrap().len(), 43);
        replay(&json).unwrap();
        let backup = json["backup"].as_array_mut().unwrap();
        backup.retain(|item| item["command"] != "combos.map");
        backup.push(json!({"command":PAIRING,"data":"excluded"}));
        assert_eq!(entries(&json).unwrap().len(), 42);
        replay(&json).unwrap();
    }

    #[test]
    fn restore_preserves_omitted_fields_and_device_bytes() {
        let mut previous = export();
        replace(&mut previous, "combos.window", "42");
        replace(&mut previous, "autoshift.timeout", "201");
        replace(&mut previous, "capsword.continuation", "4");
        let mut next = export();
        replace(&mut next, "led.brightness", "78");
        next["backup"].as_array_mut().unwrap().retain(|item| {
            let name = item["command"].as_str().unwrap();
            !["combos.", "autoshift.", "capsword."]
                .iter()
                .any(|prefix| name.starts_with(prefix))
        });
        let previous = serde_json::to_vec(&previous).unwrap();
        let next = serde_json::to_vec(&next).unwrap();
        run(&next, Some(&previous)).unwrap();
        assert!(run(&next, Some(b"{}")).is_err());
        assert!(run(b"{}", Some(&previous)).is_err());

        let mut initial = *Journal::factory().selected();
        let opaque = [
            4..84,
            1634..1637,
            1661..1895,
            4460..4466,
            6851..6852,
            6856..8192,
        ];
        for range in opaque.clone() {
            for index in range {
                initial[index] = index.wrapping_mul(17) as u8;
            }
        }
        let mut journal = Journal::new(initial).unwrap();
        for profile in [&previous, &next] {
            apply(&mut journal, profile).unwrap();
            for range in opaque.clone() {
                assert_eq!(journal.selected()[range.clone()], initial[range]);
            }
        }
        let mut focus = image::restore(journal.selected()).unwrap();
        for (name, expected) in [
            ("combos.window", "42"),
            ("autoshift.timeout", "201"),
            ("capsword.continuation", "4"),
            ("led.brightness", "78"),
        ] {
            assert_eq!(command(&mut focus, name).unwrap().trim(), expected);
        }
    }

    #[test]
    fn previous_profile_can_block_an_otherwise_valid_restore() {
        let mut previous = export();
        replace(&mut previous, "superkeys.waitfor", "2000");
        let mut next = export();
        replace(&mut next, "superkeys.waitfor", "100");
        replay(&next).unwrap();
        let previous = serde_json::to_vec(&previous).unwrap();
        let next = serde_json::to_vec(&next).unwrap();
        assert_eq!(
            run(&next, Some(&previous)).unwrap_err().to_string(),
            "live readback mismatch for superkeys.waitfor"
        );
    }

    #[test]
    fn rejects_invalid_input_without_echoing_it() {
        assert!(run(b"{", None).is_err());
        let mut json = export();
        for data in ["1\nbootloader.reboot confirm", "65536", "1  2", "private"] {
            replace(&mut json, "led.fade", data);
            assert_eq!(
                replay(&json).unwrap_err().to_string(),
                "invalid decimal data for led.fade"
            );
        }
        let mut json = export();
        json["backup"]
            .as_array_mut()
            .unwrap()
            .push(json!({"command":"private","data":"private"}));
        assert_eq!(
            replay(&json).unwrap_err().to_string(),
            "unsupported backup command"
        );
        let duplicate = json["backup"][0].clone();
        json["backup"].as_array_mut().unwrap().push(duplicate);
        assert_eq!(
            replay(&json).unwrap_err().to_string(),
            "empty or duplicate backup command"
        );
    }

    #[test]
    fn rejects_truncation_and_lossy_values() {
        let mut json = export();
        replace(&mut json, "keymap.custom", "0");
        assert!(replay(&json).is_err());
        let mut json = export();
        replace(&mut json, "colormap.map", &"16 ".repeat(1780));
        assert!(replay(&json).is_err());
        let mut json = export();
        replace(&mut json, "led.fade", "255");
        assert_eq!(
            replay(&json).unwrap_err().to_string(),
            "first stock startup mismatch for led.fade"
        );
    }

    #[test]
    fn bazecor_legacy_tables_survive_startup_in_defy_format() {
        let mut json = export();
        replace(&mut json, "palette", &"255 80 20 99 99 99 ".repeat(8));
        let combos = format!(
            "2 1 2 3 4 255 1 53980 5 6 255 255 9 1 65535 {}",
            "255 255 255 255 255 0 0 ".repeat(30)
        );
        replace(&mut json, "combos.map", &combos);
        let mut journal = Journal::factory();
        apply(&mut journal, &serde_json::to_vec(&json).unwrap()).unwrap();
        let mut focus = image::restore(journal.selected()).unwrap();
        assert_eq!(
            command(&mut focus, "palette").unwrap().trim(),
            "235 60 0 20 0 0 0 99 ".repeat(8).trim()
        );
        let expected = format!(
            "2 1 2 3 4 255 255 0 1 53980 5 6 255 255 255 255 9 1 65535 {}",
            "255 255 255 255 255 255 0 0 0 ".repeat(30)
        );
        assert_eq!(
            command(&mut focus, "combos.map").unwrap().trim(),
            expected.trim()
        );
        replace(&mut json, "combos.map", &expected);
        replace(&mut json, "palette", &"1 2 3 4 ".repeat(16));
        let original = json.clone();
        adapt_tables(&mut json).unwrap();
        assert_eq!(json, original);
    }

    #[test]
    fn malformed_legacy_tables_never_reach_the_journal() {
        for invalid in [
            json!(true),
            json!(null),
            json!([]),
            json!({"backup":[false]}),
        ] {
            assert!(replay(&invalid).is_err());
        }
        for (name, data) in [
            ("palette", "256 1 1 ".repeat(16)),
            ("palette", "1 ".repeat(47)),
            ("combos.map", "0 ".repeat(224)),
            ("combos.map", "0 ".repeat(226)),
            ("combos.map", "0 ".repeat(288)),
        ] {
            let mut json = export();
            replace(&mut json, name, &data);
            let mut journal = Journal::factory();
            let original = *journal.selected();
            assert!(apply(&mut journal, &serde_json::to_vec(&json).unwrap()).is_err());
            assert!(journal.selected() == &original);
        }
    }
}
