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
        if data.is_empty()
            || !data
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b' ')
            || data.split(' ').any(|token| token.parse::<u16>().is_err())
        {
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

pub(super) fn run(data: &[u8]) -> Result<()> {
    let json: Value = serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?;
    let entries = entries(&json)?;
    let mut journal = Journal::factory();
    let mut session = Session::open(&mut journal).map_err(|_| "cannot initialise replay")?;
    for entry in &entries {
        let line = format!("{} {}", entry.name, entry.data);
        if !command(session.focus(), &line)?.is_empty() {
            return Err(format!("unexpected response for {}", entry.name).into());
        }
    }
    command(session.focus(), "led.mode 0")?;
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
        entries.len()
    );
    if entries.iter().any(|entry| entry.name == VOLATILE) {
        println!("{VOLATILE} is volatile and resets to zero.");
    }
    let missing: Vec<_> = image::backup_commands()
        .filter(|name| !entries.iter().any(|entry| entry.name == *name))
        .collect();
    if !missing.is_empty() {
        println!(
            "Absent settings retain defaults in this replay. Missing {}",
            missing.join(", ")
        );
    }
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
        run(&serde_json::to_vec(value)?)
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
    fn rejects_invalid_input_without_echoing_it() {
        assert!(run(b"{").is_err());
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
}
