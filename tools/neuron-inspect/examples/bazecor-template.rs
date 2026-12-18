use defy_core::focus::image;
use neuron_inspect::{Result, sha256_hex};
use serde_json::Value;
use std::{fs, process::Command};

fn main() -> Result<()> {
    let output = Command::new("git")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "-C",
            "official/Bazecor",
            "show",
            "9ec3931d1bb28e31dc90676f351f2d5bcf2933af:src/defaultBackups/Defy-wireless-backup.json",
        ])
        .output()?;
    if !output.status.success()
        || sha256_hex(&output.stdout)
            != "e115cdd6c05d077d14f0bf035794f4a426fde07cce576d7a2adab448163cfb31"
    {
        return Err("pinned Bazecor wireless template unavailable".into());
    }
    let json: Value = serde_json::from_slice(&output.stdout)?;
    let mut lines = Vec::new();
    for entry in json["backup"].as_array().unwrap() {
        let name = entry["command"].as_str().unwrap();
        let data = entry["data"].as_str().unwrap().trim();
        if !image::backup_commands().any(|cmd| cmd == name) {
            assert!(data.is_empty());
            continue;
        }
        assert!(data.split(' ').all(|n| n.parse::<u16>().is_ok()));
        lines.push((name, data));
    }
    assert_eq!(lines.len(), 30);
    let index = |name| lines.iter().position(|(cmd, _)| *cmd == name).unwrap();
    let keymap = index("keymap.custom");
    let roles = index("superkeys.map");
    let entry = lines.remove(roles);
    lines.insert(keymap, entry);
    let fixture: String = lines
        .iter()
        .map(|(name, data)| format!("{name} {data}\n"))
        .collect();
    fs::create_dir_all("target/connection")?;
    fs::write("target/connection/public-template.txt", fixture)?;
    Ok(())
}
