use super::*;
use defy_core::focus::Focus;
use std::{
    collections::VecDeque,
    io::{self, Read},
};

const ID: &str = "0123456789ABCDEF";

#[derive(Default)]
struct Peer {
    device: Focus,
    buffer: VecDeque<u8>,
    writes: Vec<String>,
    ignore: Option<&'static str>,
    fragment: usize,
    save_replies: VecDeque<&'static str>,
}

impl Write for Peer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        assert!(self.buffer.is_empty());
        let line = std::str::from_utf8(bytes)
            .unwrap()
            .strip_suffix('\n')
            .unwrap();
        let name = line.split_once(' ').map_or(line, |(n, _)| n);
        if matches!(name, "hardware.settingsPages" | "settings.save") {
            self.writes.push(line.to_owned());
            let reply = self.save_replies.pop_front().unwrap();
            self.buffer.extend(format!("{reply} \r\n.\r\n").as_bytes());
            return Ok(bytes.len());
        }
        assert!(name == "led.mode" || image::backup_commands().any(|n| n == name));
        if name != line {
            self.writes.push(line.to_owned());
        }
        let mut reply = Vec::new();
        if self.ignore == Some(name) && name != line {
            reply.extend_from_slice(b"\r\n.\r\n");
        } else {
            for &b in bytes {
                if let Some(mut response) = self.device.push_stream(b) {
                    loop {
                        let packet = response.next_packet(64);
                        if packet.is_empty() {
                            break;
                        }
                        reply.extend_from_slice(packet);
                    }
                }
            }
            while self.device.remap_step() {}
        }
        self.buffer.extend(reply);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Read for Peer {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let limit = if self.fragment == 0 {
            64
        } else {
            self.fragment
        };
        let n = limit.min(out.len());
        self.buffer.read(&mut out[..n])
    }
}
impl Link for Peer {
    fn settle(&self) {}
    fn timeout(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
    fn ensure_idle(&self) -> Result<()> {
        assert!(self.buffer.is_empty());
        Ok(())
    }
}

fn seed<P: Link>(mut peer: P) -> Result<P> {
    for (name, value) in [
        ("superkeys.map", "4 1 1 1 1 0 0"),
        ("keymap.custom", "4 5"),
        ("macros.map", "6 4 0 0"),
        ("led.brightness", "42"),
        ("mouse.speedDelay", "1 2"),
        ("led.mode", "1"),
        ("combos.window", "48"),
    ] {
        write(&mut peer, name, value)?;
    }
    for (name, v) in [("palette", 255), ("colormap.map", 15)] {
        write(&mut peer, name, &text(&vec![v; count(name)]))?;
    }
    Ok(peer)
}

fn source() -> Result<Peer> {
    seed(Peer::default())
}

fn round_trip(profile: Profile) -> Result<()> {
    let mut src = source()?;
    let json = snapshot(&mut src, ID, profile)?;
    let (id, expected) = validate(json)?;
    assert_eq!(id, ID);
    assert_eq!(expected.len(), 43);
    let mut target = Peer::default();
    let applied = restore(&mut target, profile, &expected)?;
    assert_eq!(applied, expected);
    verify(&mut target, &applied, true)?;
    let position = |name: &str| {
        target
            .writes
            .iter()
            .position(|s| s.starts_with(name))
            .unwrap()
    };
    assert!(position("superkeys.map ") < position("keymap.custom "));
    assert_eq!(target.writes.last().unwrap(), "led.mode 0");
    let timing = if profile == Profile::Stock {
        "mouse.speedDelay 1 2"
    } else {
        "mouse.speedDelay 513"
    };
    assert!(target.writes.iter().any(|line| line == timing));
    Ok(())
}

#[test]
fn backup_and_restore_both_profiles() -> Result<()> {
    for profile in [Profile::Stock, Profile::Embassy] {
        round_trip(profile)?;
    }
    Ok(())
}

#[test]
fn detects_acknowledged_but_lost_setter_and_mode() -> Result<()> {
    let mut src = source()?;
    let (_, expected) = validate(snapshot(&mut src, ID, Profile::Stock)?)?;
    for name in ["led.brightness", "led.mode", "macros.map"] {
        let mut peer = Peer::default();
        write(&mut peer, "led.mode", "1")?;
        peer.ignore = Some(name);
        let after = restore(&mut peer, Profile::Stock, &expected)?;
        let why = verify(&mut peer, &after, true).unwrap_err().to_string();
        assert!(why.contains(name));
        assert!(!why.contains("42"));
    }
    Ok(())
}

#[test]
fn legacy_export_excludes_pairing_and_preserves_omissions() -> Result<()> {
    let mut src = source()?;
    let mut json = snapshot(&mut src, ID, Profile::Stock)?;
    let rows = json["backup"].as_array_mut().unwrap();
    rows.retain(|row| {
        !["combos.", "capsword.", "autoshift."]
            .iter()
            .any(|p| row["command"].as_str().unwrap().starts_with(p))
    });
    rows.push(json!({"command":"wireless.rf.syncPairing","data":""}));
    let (_, expected) = validate(json)?;
    assert_eq!(expected.len(), 35);
    let mut peer = Peer {
        fragment: 1,
        ..Peer::default()
    };
    write(&mut peer, "combos.window", "57")?;
    let after = restore(&mut peer, Profile::Stock, &expected)?;
    verify(&mut peer, &after, true)?;
    assert_eq!(read(&mut peer, "combos.window")?, [57]);
    Ok(())
}

#[test]
fn rejects_conflicting_or_incomplete_data() -> Result<()> {
    let good = snapshot(&mut source()?, ID, Profile::Stock)?;
    for (path, value) in [
        ("/neuron/id", json!("different")),
        ("/neuron/device/info/product", json!("Raise")),
        ("/backup/0/data", json!("1 2")),
        ("/backup/0/command", json!("upgrade.start")),
        ("/backup/3/data", json!("1\nled.mode 1")),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(validate(bad).is_err());
    }
    let mut bad = good;
    bad["backup"].as_array_mut().unwrap().pop();
    assert!(validate(bad).is_err());
    assert!(check_identity(ID, "other").is_err());
    check_identity(ID, &ID.to_lowercase())?;
    Ok(())
}

#[test]
fn live_write_requires_explicit_confirmation_and_separate_mode() {
    let args = |s: &str| s.split_whitespace().map(OsString::from).collect::<Vec<_>>();
    for bad in [
        "--first-save file --port tty",
        "--first-save file --port tty --confirm-restore",
        "--first-save file --port tty --confirm-first-save --write",
        "--restore file --port tty",
        "--restore file --write",
        "--restore file --confirm-restore",
        "--backup file --port tty --confirm-restore",
        "--restore file --port tty --confirm-restore --identify-crc",
    ] {
        assert!(parse(&args(bad)).is_err());
    }
    assert!(parse(&args("--restore file --port tty --confirm-restore")).is_ok());
    assert!(parse(&args("--first-save file --port tty --confirm-first-save")).is_ok());
    for name in ["--backup", "--restore", "--verify-backup"] {
        assert!(parse(&args(&format!("{name} file"))).unwrap().2.is_none());
    }
}

#[test]
fn first_save_checks_blank_snapshot_profile_and_final_result() -> Result<()> {
    const BLANK: &str = "1 0x77000 blank blank";
    let settings = capture(&mut Peer::default())?;
    for (replies, matches, confirmed, success) in [
        (vec!["1 0x75000 blank blank"], true, false, false),
        (vec!["1 0x77000 blank occupied"], true, false, false),
        (vec![BLANK, "disabled"], true, false, false),
        (vec![BLANK, "ready"], false, false, false),
        (vec![BLANK, "ready", "failed"], true, true, false),
        (vec![BLANK, "ready", "pending", "failed"], true, true, false),
        (
            vec![BLANK, "ready", "pending", "verified"],
            true,
            true,
            true,
        ),
    ] {
        let mut peer = Peer {
            save_replies: replies.into(),
            ..Peer::default()
        };
        write(&mut peer, "led.mode", "0")?;
        if !matches {
            write(&mut peer, "led.brightness", "42")?;
        }
        assert_eq!(first_save(&mut peer, &settings).is_ok(), success);
        assert_eq!(
            peer.writes
                .iter()
                .filter(|s| *s == "settings.save confirm")
                .count(),
            usize::from(confirmed)
        );
        assert!(peer.save_replies.is_empty());
    }
    Ok(())
}

#[test]
fn output_is_private_and_never_overwrites() -> Result<()> {
    let path = std::env::temp_dir().join(format!("defy-test-{}.json", std::process::id()));
    let data = snapshot(&mut source()?, ID, Profile::Stock)?;
    save(&path, &data)?;
    assert!(save(&path, &Value::Null).is_err());
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path)?.permissions()) & 0o777,
        0o600
    );
    let contents = fs::read(&path)?;
    fs::remove_file(&path)?;
    assert_eq!(serde_json::from_slice::<Value>(&contents)?, data);
    Ok(())
}

mod qemu;
