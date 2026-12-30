use crate::Manifest;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

fn directories(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.sort();
    Ok(dirs)
}

fn slug(part: &str) -> bool {
    part.starts_with(|c: char| c.is_ascii_alphanumeric())
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn check_path(id: &str) -> Result<(), String> {
    if id
        .split_once('/')
        .is_some_and(|(vendor, model)| slug(vendor) && slug(model))
    {
        Ok(())
    } else {
        Err(format!(
            "Expected vendor/model using letters, digits, underscores or hyphens, got {id:?}"
        ))
    }
}

impl Manifest {
    pub fn symbol(&self) -> String {
        let mut name = format!("{}_{}", self.keyboard.vendor, self.device_model())
            .to_uppercase()
            .replace('-', "_");
        if name.as_bytes()[0].is_ascii_digit() {
            name.insert(0, '_');
        }
        name
    }

    fn check_limits(&self) -> Result<(), String> {
        for f in &self.firmware {
            let supported = f.controller.capabilities();
            for (name, enabled, available) in [
                ("audio", self.features.audio, supported.audio),
                ("battery", self.features.battery, supported.battery),
                ("bluetooth", self.features.bluetooth, supported.bluetooth),
                ("lighting", self.features.lighting, supported.lighting),
                ("rf", self.features.rf, supported.rf),
            ] {
                if enabled && !available {
                    return Err(format!(
                        "{} does not support {name}. Disable it under [features] or select compatible hardware",
                        f.board
                    ));
                }
            }
            if let Some(limits) = f.controller.wiring() {
                let keys = &self.layout.keys;
                let left = keys
                    .iter()
                    .filter(|k| k.at[1] < self.matrix.columns / 2)
                    .count();
                if left * 2 != keys.len()
                    || self.leds.count != 0 && usize::from(self.leds.count) != keys.len()
                {
                    return Err(format!(
                        "{} needs equal sized halves and either zero LEDs or one per switch",
                        f.board
                    ));
                }
                for k in keys {
                    if k.switch
                        .is_none_or(|[r, c]| r >= limits.rows || c >= limits.columns)
                    {
                        return Err(format!(
                            "Key {:?} needs a switch within the {} by {} electrical matrix on its half",
                            k.at, limits.rows, limits.columns
                        ));
                    }
                    if k.rgb
                        .is_some_and(|rgb| rgb.iter().any(|&channel| channel >= limits.channels))
                    {
                        return Err(format!(
                            "Key {:?} needs RGB channels below {}",
                            k.at, limits.channels
                        ));
                    }
                    if let Some(led) = k.led
                        && (usize::from(led) < left) != (k.at[1] < self.matrix.columns / 2)
                    {
                        return Err(format!("Key {:?} needs an LED on its own half", k.at));
                    }
                }
            }
        }
        if usize::from(self.matrix.rows) > config_protocol::KEY_BYTES / 2
            || self.matrix.columns > u16::BITS as u8
        {
            return Err("HID supports up to 8 rows and 16 columns".into());
        }
        if self.layers.len() > 10
            || self
                .layers
                .iter()
                .any(|l| l.name.len() > keyboard_links::LAYER_NAME_BYTES || l.name.contains('\0'))
        {
            return Err("Use at most 10 layers with names up to 12 UTF-8 bytes and no NUL".into());
        }
        if self.leds.palette.len() > 16 || usize::from(self.leds.count) * 10 > usize::from(u16::MAX)
        {
            return Err(
                "Lighting exceeds the 16 colour palette or the 65535 byte HID table limit".into(),
            );
        }
        let f = &self.features;
        let minimum = self.positions() * 20
            + usize::from(f.multi) * 1548
            + usize::from(f.chords) * 578
            + usize::from(f.macros) * 2048
            + usize::from(f.lighting) * (64 + usize::from(self.leds.count) * 5);
        if minimum > config_protocol::RECORD_LIMIT {
            return Err(format!(
                "The settings tables require {minimum} bytes, exceeding the {} byte record limit",
                config_protocol::RECORD_LIMIT
            ));
        }
        let mut buffer = [0; config_protocol::MAX_MESSAGE];
        let description = config_protocol::Description {
            protocol: config_protocol::VERSION,
            vendor: &self.keyboard.vendor,
            model: self.device_model(),
            board: self
                .firmware
                .iter()
                .map(|f| f.board.as_str())
                .max_by_key(|s| s.len())
                .unwrap_or("virtual"),
            version: env!("CARGO_PKG_VERSION"),
            rows: self.matrix.rows,
            columns: self.matrix.columns,
            layers: 10,
            scalars: 64,
            tables: [u16::MAX; 6],
            layer_name_bytes: keyboard_links::LAYER_NAME_BYTES as u8,
            chip_id: Some([u32::MAX; 2]),
            chip_info: Some([u32::MAX; 5]),
        };
        if config_protocol::encode(
            &config_protocol::Response::Description(description),
            &mut buffer,
        )
        .is_none()
        {
            return Err("Shorten vendor or device_model to fit the HID description".into());
        }
        if self.multi_actions().len() > 129 {
            return Err("Use at most 129 multi actions".into());
        }
        Ok(())
    }
}

pub fn catalogue(root: &Path, only: Option<&str>) -> Result<Vec<Manifest>, String> {
    let mut boards = Vec::new();
    for vendor in directories(root)? {
        for model in directories(&vendor)? {
            if only.is_some_and(|id| model != root.join(id)) {
                continue;
            }
            let path = model.join("keyboard.toml");
            if !path
                .try_exists()
                .map_err(|e| format!("{}: {e}", path.display()))?
            {
                continue;
            }
            let fail = |msg: String| format!("{}: {msg}", path.display());
            let text = fs::read_to_string(&path).map_err(|e| fail(e.to_string()))?;
            let m = Manifest::parse_with_layout(&text, |sibling| {
                if !slug(sibling) {
                    return None;
                }
                fs::read_to_string(vendor.join(sibling).join("keyboard.toml")).ok()
            })
            .map_err(|e| fail(e.to_string()))?;
            let id = format!("{}/{}", m.keyboard.vendor, m.keyboard.model);
            check_path(&id).map_err(&fail)?;
            if root.join(&id) != model {
                return Err(fail(format!("Expected directory {id}")));
            }
            if !text
                .lines()
                .map(str::trim)
                .skip_while(|s| *s != "[features]")
                .skip(1)
                .take_while(|s| !s.starts_with('['))
                .filter(|s| !s.starts_with('#'))
                .filter_map(|s| s.split_once('=').map(|(key, _)| key.trim()))
                .is_sorted()
            {
                return Err(fail("List features alphabetically".into()));
            }
            boards.push(m);
        }
    }
    if let Some(id) = only
        && boards.is_empty()
    {
        return Err(format!("No keyboard.toml for {id}"));
    }
    validate(&boards)?;
    Ok(boards)
}

pub fn validate(boards: &[Manifest]) -> Result<(), String> {
    let mut identities = BTreeSet::new();
    let mut symbols = BTreeSet::new();
    let mut artifacts = BTreeSet::new();
    let mut published = BTreeSet::new();
    let mut previews = BTreeMap::new();
    let mut demo = false;
    for m in boards {
        let fail = |msg: String| {
            format!(
                "{}/{}/keyboard.toml: {msg}",
                m.keyboard.vendor, m.keyboard.model
            )
        };
        m.check_limits().map_err(&fail)?;
        if m.keyboard.demo && demo {
            return Err(fail("Only one keyboard can be the default demo".into()));
        }
        demo |= m.keyboard.demo;
        for name in std::iter::once(m.device_model())
            .chain(m.keyboard.aliases.iter().map(|a| a.model.as_str()))
        {
            let key = format!("{}/{name}", m.keyboard.vendor);
            check_path(&key).map_err(&fail)?;
            if !identities.insert(key.clone()) {
                return Err(fail(format!("Duplicate keyboard identity or alias {key}")));
            }
        }
        if !symbols.insert(m.symbol()) {
            return Err(fail(format!("Duplicate generated name {}", m.symbol())));
        }
        for f in &m.firmware {
            let artifact = f.artifact();
            if !artifacts.insert((f.controller.mcu().target(), artifact.to_ascii_lowercase())) {
                return Err(fail(format!("Duplicate firmware output {artifact}")));
            }
            if f.first_install.is_some() || f.controller.paired_uf2() {
                let mut images = BTreeSet::new();
                for (_, name) in f.components() {
                    if !images.insert(name.clone()) {
                        continue;
                    }
                    if !published.insert(name.to_ascii_lowercase()) {
                        return Err(fail(format!("Duplicate web firmware output {name}")));
                    }
                }
            }
        }
        for action in m.preview.values() {
            if previews
                .insert(action.code, action.clone())
                .is_some_and(|prior| prior != *action)
            {
                return Err(fail(format!("Conflicting preview code {:#x}", action.code)));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPLIT: &str = include_str!("../../../fixtures/keyboards/example/corne-42/keyboard.toml");
    const STM: &str = include_str!("../../../keyboards/zsa/voyager-classic/keyboard.toml");

    #[test]
    fn identity_aliases_and_outputs_are_unique_but_usb_ids_need_not_be() {
        let base = Manifest::parse(SPLIT).unwrap();
        let mut variant = Manifest::parse(&SPLIT.replace("corne-42", "variant")).unwrap();
        validate(&[base.clone(), variant.clone()]).unwrap();
        variant.keyboard.aliases.push(crate::Alias {
            model: base.keyboard.model.clone(),
            usb_only: false,
        });
        assert!(
            validate(&[base.clone(), variant.clone()])
                .unwrap_err()
                .contains("identity")
        );
        variant.keyboard.aliases.clear();
        variant.firmware[0].artifact = base.firmware[0].artifact.clone();
        assert!(
            validate(&[base, variant])
                .unwrap_err()
                .contains("firmware output")
        );
    }

    #[test]
    fn checks_protocol_limits_wiring_and_hardware() {
        let mut board = Manifest::parse(STM).unwrap();
        let check = |b: &Manifest| validate(std::slice::from_ref(b)).unwrap_err();
        board.layout.keys[0].switch = Some([6, 0]);
        assert!(check(&board).contains("electrical"));
        board.layout.keys[0].switch = Some([0, 1]);
        board.features.bluetooth = true;
        assert!(check(&board).contains("bluetooth"));
        board.features.bluetooth = false;
        board.matrix.rows = 9;
        assert!(check(&board).contains("8 rows"));
        board.matrix.rows = 5;
        board.keyboard.device_model = Some("k".repeat(config_protocol::MAX_MESSAGE));
        assert!(check(&board).contains("HID description"));
    }

    #[test]
    fn old_controller_names_and_explicit_drivers_remain_compatible() {
        let old = Manifest::parse(&STM.replace("stm32f303-ignition", "voyager-classic")).unwrap();
        let inferred = Manifest::parse(
            &STM.lines()
                .filter(|line| !line.starts_with("driver =") && !line.starts_with("artifact ="))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let firmware = &inferred.firmware[0];
        assert_eq!(firmware.artifact(), old.firmware[0].artifact());
        assert_eq!(firmware.controller, old.firmware[0].controller);
        assert_eq!(
            firmware.controller.installer().unwrap().driver,
            old.firmware[0]
                .first_install
                .as_ref()
                .unwrap()
                .driver
                .unwrap()
        );
    }
}
