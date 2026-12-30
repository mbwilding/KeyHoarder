//! Shared conversion for live Focus settings and Bazecor exports.
use crate::{Driver, Target};
use keyboard_settings::{Field, LAYER_NAMES_COUNT, MAX_RECORD, Model};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Export {
    backup: Vec<Entry>,
    neuron: Neuron,
}

#[derive(Deserialize)]
struct Entry {
    command: String,
    data: String,
}

#[derive(Deserialize)]
struct Neuron {
    device: Device,
}

#[derive(Deserialize)]
struct Device {
    usb: Usb,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Usb {
    vendor_id: u16,
    product_id: u16,
}

const FIELDS: &[(&str, Field)] = &[
    ("idleleds.true_sleep", Field::SleepEnabled),
    ("idleleds.true_sleep_time", Field::SleepDelay),
    ("idleleds.time_limit", Field::WiredIdle),
    ("idleleds.wireless", Field::WirelessIdle),
    ("mouse.speed", Field::MouseSpeed),
    ("mouse.speedDelay", Field::MouseRepeat),
    ("mouse.accelSpeed", Field::MouseAcceleration),
    ("mouse.accelDelay", Field::MouseAccelerationInterval),
    ("mouse.wheelSpeed", Field::ScrollSpeed),
    ("mouse.wheelDelay", Field::ScrollRepeat),
    ("mouse.speedLimit", Field::MouseMaxSpeed),
    ("wireless.battery.savingMode", Field::BatterySaving),
    ("wireless.rf.power", Field::TransmitPower),
    ("wireless.rf.channelHop", Field::ChannelHop),
    ("led.brightness", Field::WiredKeys),
    ("led.brightnessUG", Field::WiredUnderglow),
    ("led.brightness.wireless", Field::WirelessKeys),
    ("led.brightnessUG.wireless", Field::WirelessUnderglow),
    ("qukeys.overlapThreshold", Field::Overlap),
    ("qukeys.minimumHoldTime", Field::MinimumHold),
    ("qukeys.minimumPriorInterval", Field::TypingProtection),
    ("superkeys.holdstart", Field::HoldTime),
    ("superkeys.timeout", Field::DoubleTapWindow),
    ("combos.window", Field::ChordWindow),
    ("combos.idleTime", Field::ChordIdle),
    ("autoshift.timeout", Field::AutoShiftHold),
    ("autoshift.enabled", Field::AutoShiftEnabled),
    ("capsword.timeout", Field::CapsWordIdleTimeout),
    ("capsword.enabled", Field::CapsWordEnabled),
];

const STOCK_ONLY: &[&str] = &[
    "led.fade",
    "qukeys.holdTimeout",
    "superkeys.waitfor",
    "superkeys.repeat",
    "superkeys.overlap",
];

pub struct Backup {
    pub target: Target,
    pub model: Model,
}

pub(super) type Settings = BTreeMap<&'static str, Vec<u16>>;

pub(super) fn commands(target: Target) -> impl Iterator<Item = (&'static str, usize)> {
    let model = Model::for_board(target.keyboard);
    let board = target.keyboard;
    FIELDS
        .iter()
        .map(|&(name, _)| name)
        .chain(STOCK_ONLY.iter().copied())
        .chain([
            "capsword.continuation",
            "keymap.onlyCustom",
            "settings.defaultLayer",
        ])
        .map(|name| (name, 1))
        .chain([
            ("superkeys.map", model.multi_actions().len()),
            ("keymap.custom", board.positions() * LAYER_NAMES_COUNT),
            ("combos.map", model.chords().len()),
            ("macros.map", model.macros().len()),
            ("palette", model.palette().len()),
            ("colormap.map", usize::from(board.leds) * LAYER_NAMES_COUNT),
        ])
}

pub(super) fn values(raw: &str) -> Result<Vec<u16>, std::num::ParseIntError> {
    raw.split_ascii_whitespace().map(str::parse).collect()
}

fn invalid() -> String {
    "Choose a complete Bazecor JSON backup for this keyboard.".into()
}

impl Backup {
    pub fn parse(target: Target, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 512 * 1024 {
            return Err(invalid());
        }
        let file: Export = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let usb = file.neuron.device.usb;
        if target.profile.driver != Driver::FocusN2
            || (usb.vendor_id, usb.product_id) != target.usb()
        {
            return Err(invalid());
        }
        let mut data = BTreeMap::new();
        for entry in file.backup {
            if data.insert(entry.command, entry.data).is_some() {
                return Err(invalid());
            }
        }
        data.remove("wireless.rf.syncPairing");
        let mut settings = Settings::new();
        for (name, _) in commands(target) {
            let raw = data.remove(name).ok_or_else(invalid)?;
            settings.insert(name, values(&raw).map_err(|_| invalid())?);
        }
        if !data.is_empty() {
            return Err(invalid());
        }
        Self::from_settings(target, &settings)
    }

    pub(super) fn from_settings(target: Target, settings: &Settings) -> Result<Self, String> {
        for (name, count) in commands(target) {
            if settings.get(name).is_none_or(|v| v.len() != count) {
                return Err(format!("Incomplete settings for {name}."));
            }
        }
        let invalid = || "The keyboard settings are incompatible with this firmware.".to_string();
        let mut model = Model::for_board(target.keyboard);
        for &(name, field) in FIELDS {
            let value = match field {
                // HACK: These always seem to auto enable
                Field::AutoShiftEnabled | Field::CapsWordEnabled => 0,
                _ => settings[name][0],
            };
            model
                .set(field, value)
                .map_err(|_| format!("Unsupported value for {name}."))?;
        }
        let mask = settings["capsword.continuation"][0];
        for (field, bit) in [
            (Field::ContinueOnDigits, 1),
            (Field::ContinueOnBackspace, 4),
        ] {
            model
                .set(field, u16::from(mask & bit != 0))
                .map_err(|_| invalid())?;
        }
        if settings["keymap.onlyCustom"][0] != 1 {
            return Err("Only custom layouts saved on the keyboard are supported.".into());
        }
        let layer = settings["settings.defaultLayer"][0];
        if usize::from(layer) >= LAYER_NAMES_COUNT && layer != 0x7e {
            return Err(invalid());
        }
        model.set_default_layer(layer);
        model
            .set_multi_actions(0, &settings["superkeys.map"])
            .map_err(|_| invalid())?;
        model
            .set_keys(0, &settings["keymap.custom"])
            .map_err(|_| invalid())?;
        let chords = &settings["combos.map"];
        if chords[0] > 32 {
            return Err(invalid());
        }
        model.set_chords(chords).map_err(|_| invalid())?;
        let bytes = |name: &str| {
            settings[name]
                .iter()
                .copied()
                .map(u8::try_from)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| invalid())
        };
        model
            .set_macros(0, &bytes("macros.map")?)
            .map_err(|_| invalid())?;
        model
            .set_palette(0, &bytes("palette")?)
            .map_err(|_| invalid())?;
        model
            .set_colors(0, &bytes("colormap.map")?)
            .map_err(|_| invalid())?;
        model.set_mode(0).map_err(|_| invalid())?;
        while model.remap_step() {}
        model
            .encode_record(&mut [0; MAX_RECORD])
            .map_err(|_| "The settings do not fit the keyboard.")?;
        Ok(Self { target, model })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(in crate::dygma) fn fixture() -> serde_json::Value {
        use serde_json::json;
        let mut commands = Vec::new();
        for &(name, field) in FIELDS {
            commands.push(json!({"command":name, "data":field.range().0.to_string()}));
        }
        for name in STOCK_ONLY {
            commands.push(json!({"command":name, "data":"0"}));
        }
        for (name, count, value) in [
            ("superkeys.map", 774, 0),
            ("keymap.custom", 800, 4),
            ("keymap.onlyCustom", 1, 1),
            ("settings.defaultLayer", 1, 2),
            ("combos.map", 289, 0),
            ("macros.map", 2048, 0),
            ("palette", 64, 255),
            ("colormap.map", 1780, 0),
            ("capsword.continuation", 1, 5),
        ] {
            commands.push(json!({"command":name,"data":format!("{value} ").repeat(count)}));
        }
        json!({"neuron":{"device":{"usb":{"vendorId":0x35ef,"productId":18}}},"backup":commands})
    }

    #[test]
    fn strict_import_and_safe_queries() {
        use serde_json::json;
        let target = crate::targets()
            .find(|t| t.keyboard.model == "defy")
            .unwrap();
        let parse = |file: &serde_json::Value| Backup::parse(target, file.to_string().as_bytes());
        let mut file = fixture();
        file["backup"]
            .as_array_mut()
            .unwrap()
            .push(json!({"command":"wireless.rf.syncPairing","data":""}));
        let b = parse(&file).unwrap();
        assert_eq!(commands(target).count(), 43);
        assert!(commands(target).all(|(name, _)| !name.contains("syncPairing")));
        assert_eq!(b.model.key(799), Some(4));
        assert_eq!(b.model.default_layer(), 2);
        assert_eq!(Field::AutoShiftEnabled.get(b.model.settings()), 0);
        assert_eq!(Field::CapsWordEnabled.get(b.model.settings()), 0);
        assert_eq!(Field::ContinueOnBackspace.get(b.model.settings()), 1);
        assert_eq!(Field::ContinueOnDigits.get(b.model.settings()), 1);
        for command in ["upgrade.neuron", "combos.map", "version\nupgrade.start"] {
            let extra = json!({"command":command,"data":"0"});
            let mut f = file.clone();
            f["backup"].as_array_mut().unwrap().push(extra);
            assert!(parse(&f).is_err());
        }
        for value in ["", "a", "0 1", "65536", "2"] {
            let mut f = file.clone();
            f["backup"][0]["data"] = json!(value);
            assert!(parse(&f).is_err());
        }
        file["neuron"]["device"]["usb"]["productId"] = json!(19);
        assert!(parse(&file).is_err());
    }
}
