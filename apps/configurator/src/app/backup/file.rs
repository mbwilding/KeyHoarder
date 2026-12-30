use crate::app::Keyboard;
use crate::model::words;
use chrono::Local;
use config_protocol::Table;
use keyboard_settings::Model;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Group = BTreeMap<String, Setting>;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum Setting {
    Toggle(bool),
    Number(u16),
    Group(Group),
}

impl Setting {
    fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Group(fields) => fields.get(key),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format_version: u8,
    vendor: String,
    model: String,
    default_layer: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    screens: Option<Vec<u8>>,
    lighting_mode: Option<u8>,
    palette_rgbw: Option<Vec<[u8; 4]>>,
    settings: Group,
    layers: Vec<Layer>,
    tables: Tables,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    name: String,
    keys: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    colours: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tables {
    multi_actions: Vec<u16>,
    chords: Vec<u16>,
    macros: Vec<u8>,
}

pub(super) fn name(kb: &Keyboard) -> String {
    let device = &kb.device;
    let id = format!("{}-{}", device.vendor, device.model)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let stem = if id.is_empty() { "keyboard" } else { &id };
    format!("{stem}-{}.toml", Local::now().format("%Y-%m-%d-%H-%M-%S"))
}

fn trim_padding<T: Copy + PartialEq + Default>(data: &[T], defaults: &[T]) -> Vec<T> {
    let used = data
        .iter()
        .enumerate()
        .rposition(|(i, v)| defaults.get(i).copied().unwrap_or_default() != *v)
        .map_or(0, |i| i + 1);
    data[..used].to_vec()
}

fn settings_group(kb: &Keyboard, settings: &keyboard_settings::Settings) -> Group {
    let mut root = Group::new();
    for &field in kb.fields.iter().flatten() {
        let mut group = &mut root;
        let (&key, parents) = field.path().split_last().expect("a setting has a name");
        for &name in parents {
            let Setting::Group(next) = group
                .entry(name.into())
                .or_insert_with(|| Setting::Group(Group::new()))
            else {
                unreachable!("a group cannot also be a setting");
            };
            group = next;
        }
        let raw = field.get(settings);
        let value = if field.range() == (0, 1) {
            Setting::Toggle(raw != 0)
        } else {
            Setting::Number(raw)
        };
        group.insert(key.into(), value);
    }
    root
}

pub(super) fn encode(kb: &Keyboard) -> Result<Vec<u8>, String> {
    let table = |id: Table| &kb.tables[id as usize];
    let lighting = kb.layout.is_none_or(|b| b.features.lighting);
    let colours: &[u8] = if lighting { table(Table::Colors) } else { &[] };
    let count = kb.layer_names.len();
    if count == 0 || kb.keys.len() != count * kb.positions() || !colours.len().is_multiple_of(count)
    {
        return Err(tr!("backup.the_keyboard_has_an_incomplete_layout").into());
    }
    let leds = colours.len() / count;
    let layers = kb
        .layer_names
        .iter()
        .enumerate()
        .map(|(i, name)| Layer {
            name: name.clone(),
            keys: kb.keys[i * kb.positions()..(i + 1) * kb.positions()].to_vec(),
            colours: colours[i * leds..(i + 1) * leds].to_vec(),
        })
        .collect();
    let defaults = kb.model().ok_or(tr!("native.unknown_keyboard"))?;
    let backup = Backup {
        format_version: 1,
        vendor: kb.device.vendor.clone(),
        model: kb.device.model.clone(),
        default_layer: kb.default_layer,
        screens: kb.screens.map(|s| s.encode()[..s.wire_len()].to_vec()),
        lighting_mode: lighting.then_some(kb.mode),
        palette_rgbw: lighting.then(|| table(Table::Palette).as_chunks::<4>().0.to_vec()),
        settings: settings_group(kb, &kb.settings),
        layers,
        tables: Tables {
            multi_actions: trim_padding(&words(table(Table::MultiActions)), &[]),
            chords: trim_padding(&words(table(Table::Chords)), defaults.chords()),
            macros: trim_padding(table(Table::Macros), &[]),
        },
    };
    toml::to_string(&backup)
        .map(String::into_bytes)
        .map_err(|e| tr!("backup.cannot_create_a_backup_e", e = e))
}

pub(super) fn decode(kb: &Keyboard, bytes: &[u8]) -> Result<Model, String> {
    if bytes.len() > 256 * 1024 {
        return Err(tr!("backup.this_file_is_too_large_for_a").into());
    }
    let raw = std::str::from_utf8(bytes).map_err(|_| tr!("backup.choose_toml_backup"))?;
    let mut file: Backup = toml::from_str(raw)
        .map_err(|e| tr!("backup.invalid_toml_backup_error", error = e.message()))?;
    let same_model = file.model == kb.device.model
        || kb.layout.is_some() && keyboards::find(&file.vendor, &file.model) == kb.layout;
    if file.format_version != 1 || file.vendor != kb.device.vendor || !same_model {
        return Err(tr!("backup.choose_model_backup").into());
    }
    let size = |id: Table| kb.tables[id as usize].len();
    let mut table = file.tables;
    let lighting = kb.layout.is_none_or(|b| b.features.lighting);
    let colours = if lighting { size(Table::Colors) } else { 0 };
    if file.layers.len() != kb.layer_names.len()
        || (usize::from(file.default_layer) >= file.layers.len() && file.default_layer != 0x7e)
        || file.lighting_mode.is_some() != lighting
        || file
            .lighting_mode
            .is_some_and(|mode| !kb.supports_effect(mode))
        || file.palette_rgbw.as_ref().map(|p| p.len() * 4) != lighting.then(|| size(Table::Palette))
        || table.multi_actions.len() * 2 > size(Table::MultiActions)
        || table.chords.len() * 2 > size(Table::Chords)
        || table.macros.len() > size(Table::Macros)
        || file.layers.iter().any(|l| {
            l.keys.len() != kb.positions() || l.colours.len() * file.layers.len() != colours
        })
    {
        return Err(tr!("backup.the_backup_does_not_match_this_keyboard").into());
    }
    table.multi_actions.resize(size(Table::MultiActions) / 2, 0);
    table.macros.resize(size(Table::Macros), 0);
    let mut model = kb.model().ok_or(tr!("native.unknown_keyboard"))?;
    if let Some(data) = file.screens {
        model.screens = Some(
            keyboard_screens::Screens::decode(&data)
                .ok_or(tr!("backup.that_file_is_not_a_settings_backup"))?,
        );
    }
    let colours = keyboard_settings::Field::BluetoothColours;
    if kb.fields.contains(&Some(colours))
        && let Some(Setting::Group(lighting)) = file.settings.get_mut("lighting")
    {
        lighting
            .entry("bluetooth_colours".into())
            .or_insert(Setting::Toggle(colours.get(model.settings()) != 0));
    }
    for &field in kb.fields.iter().flatten() {
        let name = field.name();
        let (&group, path) = field.path().split_first().expect("a setting has a group");
        let value = file
            .settings
            .get(group)
            .and_then(|root| path.iter().try_fold(root, |node, &key| node.get(key)));
        let raw = match value {
            Some(Setting::Toggle(b)) if field.range() == (0, 1) => Some(u16::from(*b)),
            Some(Setting::Number(n)) if field.range() != (0, 1) => Some(*n),
            _ => None,
        };
        if !raw.is_some_and(|n| model.set(field, n).is_ok()) {
            return Err(tr!(
                "backup.missing_or_invalid_setting_for_name",
                name = name
            ));
        }
    }
    if settings_group(kb, model.settings()) != file.settings {
        return Err(tr!("backup.the_backup_contains_unknown_settings").into());
    }
    model.set_keyscan(kb.keyscan);
    model.set_default_layer(file.default_layer.into());
    if let (Some(mode), Some(palette)) = (file.lighting_mode, file.palette_rgbw) {
        model
            .set_mode(mode)
            .map_err(|_| tr!("backup.invalid_lighting_mode"))?;
        model
            .set_palette(0, palette.as_flattened())
            .map_err(|_| tr!("backup.invalid_palette"))?;
    }
    model
        .set_multi_actions(0, &table.multi_actions)
        .map_err(|_| tr!("backup.invalid_multi_actions"))?;
    model
        .set_chord_words(0, &table.chords)
        .map_err(|_| tr!("backup.invalid_chords"))?;
    model
        .set_macros(0, &table.macros)
        .map_err(|_| tr!("backup.invalid_macros"))?;
    for (i, layer) in file.layers.iter().enumerate() {
        model
            .set_layer_name(i, &layer.name)
            .map_err(|_| tr!("backup.invalid_layer_name"))?;
        model
            .set_keys(i * kb.positions(), &layer.keys)
            .map_err(|_| tr!("backup.invalid_keymap"))?;
        model
            .set_colors(i * layer.colours.len(), &layer.colours)
            .map_err(|_| tr!("backup.invalid_layer_colors"))?;
    }
    while model.remap_step() {}
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{State, Tone};

    #[test]
    fn screen_backup_round_trips_and_malformed_layouts_are_rejected() {
        let mut state = State::new();
        state.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI_36);
        let mut layout =
            keyboard_screens::Layout::factory(true, keyboard_screens::DisplayMode::Light);
        layout.enabled = false;
        layout.widgets[3] = Some(keyboard_screens::Kind::Picture.widget(5, 45, 3));
        layout.media = keyboard_screens::Media::new(18, 18, &[12; 10]).unwrap();
        layout.media.set(3239);
        state.set_screen(1, layout);
        let kb = state.ready().unwrap();
        let bytes = encode(kb).unwrap();
        assert_eq!(decode(kb, &bytes).unwrap().screens, kb.screens);
        let mut backup: Backup = toml::from_slice(&bytes).unwrap();
        backup.screens.as_mut().unwrap()[4] = 255;
        assert!(decode(kb, toml::to_string(&backup).unwrap().as_bytes()).is_err());
        backup.screens = None;
        assert!(
            decode(kb, toml::to_string(&backup).unwrap().as_bytes())
                .unwrap()
                .screens
                .is_none()
        );
    }

    #[test]
    fn older_defy_backups_default_to_bluetooth_colours() {
        let mut state = State::new();
        state.connect_virtual(&keyboards::DYGMA_DEFY);
        let kb = state.ready().unwrap();
        let mut backup: Backup = toml::from_slice(&encode(kb).unwrap()).unwrap();
        let Some(Setting::Group(lighting)) = backup.settings.get_mut("lighting") else {
            panic!()
        };
        assert!(lighting.remove("bluetooth_colours").is_some());
        let bytes = toml::to_string(&backup).unwrap();
        let model = decode(kb, bytes.as_bytes()).unwrap();
        assert_eq!(
            keyboard_settings::Field::BluetoothColours.get(model.settings()),
            1
        );
    }

    #[test]
    fn toml_round_trips_all_layouts_and_omits_inapplicable_settings() {
        for board in keyboards::ALL {
            let mut state = State::new();
            state.connect_virtual(board);
            state.add_macro();
            state.ui.macro_text = rune::TextEdit::new("ok");
            state.add_text();
            state.add_chord();
            state.toggle_chord_key(0);
            state.toggle_chord_key(1);
            state.set_chord_action(6);
            state.ui.selected = Some(18);
            state.ui.slot = 3;
            state.pick(5);
            state.set_default_layer(2);
            if board.features.lighting {
                state.set_mode(1);
                state.set_setting(keyboard_settings::Field::AnimationSpeed, 175);
            }
            let kb = state.ready().unwrap();
            let bytes = encode(kb).unwrap();
            let contents = std::str::from_utf8(&bytes).unwrap();
            assert!(!contents.contains("keyscan"));
            assert_eq!(
                contents.contains("[settings.caps_word]"),
                board.features.caps_word
            );
            assert_eq!(
                contents.contains("continue_on_backspace = true"),
                board.features.caps_word
            );
            assert_eq!(
                contents.contains("[settings.power]"),
                board.features.battery_settings
            );
            assert_eq!(
                contents.contains("[settings.lighting.wired]"),
                board.features.lighting
            );
            for field in ["transmit_power =", "channel_hop ="] {
                assert_eq!(contents.contains(field), board.features.rf);
            }
            assert_eq!(
                contents.contains("underglow_brightness"),
                board.features.lighting && !board.strips.is_empty()
            );
            for field in [
                "lighting_mode",
                "palette_rgbw",
                "animation_speed_percent",
                "colours",
            ] {
                assert_eq!(contents.contains(field), board.features.lighting);
            }
            let mut target = State::new();
            target.connect_virtual(board);
            target.read(Ok(bytes));
            assert_eq!(
                target.notice.as_ref().unwrap().0,
                Tone::Good,
                "{} {:?}",
                board.name,
                target.notice
            );
            assert_eq!(target.ready().unwrap().tables, kb.tables, "{}", board.name);
            assert_eq!(target.record(), state.record(), "{}", board.name);
        }
    }

    #[test]
    #[ignore = "set KEYHOARDER_BACKUP to a KeyHoarder TOML backup"]
    fn private_backup_round_trip() {
        let bytes = std::fs::read(std::env::var_os("KEYHOARDER_BACKUP").unwrap()).unwrap();
        let Ok(file) = toml::from_slice::<Backup>(&bytes) else {
            panic!("Invalid TOML backup");
        };
        let board = keyboards::find(&file.vendor, &file.model).expect("Unknown keyboard model");
        let load = |bytes| {
            let mut state = State::new();
            state.connect_virtual(board);
            state.read(Ok(bytes));
            assert_eq!(state.notice.as_ref().unwrap().0, Tone::Good);
            state
        };
        let state = load(bytes);
        let restored = load(encode(state.ready().unwrap()).unwrap());
        assert!(restored.record() == state.record());
    }

    #[test]
    fn trimmed_tables_never_import_factory_actions() {
        let mut state = State::new();
        state.connect_demo();
        let kb = state.ready().unwrap();
        let mut file: Backup = toml::from_slice(&encode(kb).unwrap()).unwrap();
        assert_eq!(file.tables.multi_actions[..5], [262, 281, 2329, 283, 1]);
        assert_eq!(
            file.tables.multi_actions.len(),
            6 * keyboards::DYGMA_DEFY.multi_actions.len() - 1
        );
        assert!(file.tables.macros.is_empty());
        file.tables.multi_actions.clear();
        file.tables.macros = vec![8, 4];
        let model = decode(kb, toml::to_string(&file).unwrap().as_bytes()).unwrap();
        assert!(model.multi_actions().iter().all(|&word| word == 0));
        assert_eq!(&model.macros()[..2], &[8, 4]);
        assert!(model.macros()[2..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn invalid_files_are_rejected_before_live_edits() {
        let mut state = State::new();
        state.connect_demo();
        let bytes = encode(state.ready().unwrap()).unwrap();
        let mut file: Backup = toml::from_slice(&bytes).unwrap();
        let original = state.record().unwrap();
        file.default_layer = 2;
        let mut reject = |contents: Vec<u8>| {
            state.read(Ok(contents));
            assert_eq!(state.notice.as_ref().unwrap().0, Tone::Bad);
            assert!(!state.ready().unwrap().dirty);
            assert_eq!(state.record().unwrap(), original);
        };
        reject(b"bad toml".to_vec());
        file.model = "voyager-classic".into();
        reject(toml::to_string(&file).unwrap().into_bytes());
        file.model = "defy".into();
        let original = toml::to_string(&file).unwrap();
        for value in ["0", "201", "true"] {
            reject(
                original
                    .replace(
                        "animation_speed_percent = 100",
                        &format!("animation_speed_percent = {value}"),
                    )
                    .into_bytes(),
            );
        }
        reject(
            original
                .replace("continue_on_digits = true", "continue_on_digits = 1")
                .into_bytes(),
        );
        reject(format!("{original}\n[settings.extra]\nfoo = 3").into_bytes());
        file.layers[0].keys.pop();
        reject(toml::to_string(&file).unwrap().into_bytes());
    }
}
