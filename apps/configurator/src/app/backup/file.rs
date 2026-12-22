use crate::app::Keyboard;
use crate::model::words;
use chrono::Local;
use config_protocol::Table;
use keyboard_settings::Model;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format_version: u8,
    vendor: String,
    model: String,
    default_layer: u8,
    lighting_mode: Option<u8>,
    palette_rgbw: Option<Vec<[u8; 4]>>,
    settings: BTreeMap<String, u16>,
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

fn trim_padding<T: Copy + PartialEq>(data: &[T], defaults: &[T]) -> Vec<T> {
    let used = data
        .iter()
        .enumerate()
        .rposition(|(i, v)| defaults.get(i) != Some(v))
        .map_or(0, |i| i + 1);
    data[..used].to_vec()
}

pub(super) fn encode(kb: &Keyboard) -> Result<Vec<u8>, String> {
    let table = |id: Table| &kb.tables[id as usize];
    let lighting = kb.layout.is_none_or(|b| b.features.lighting);
    let colours: &[u8] = if lighting { table(Table::Colors) } else { &[] };
    let count = kb.layer_names.len();
    if count == 0 || kb.keys.len() != count * kb.positions() || !colours.len().is_multiple_of(count)
    {
        return Err("The keyboard has an incomplete layout.".into());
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
    let defaults = Model::default();
    let backup = Backup {
        format_version: 1,
        vendor: kb.device.vendor.clone(),
        model: kb.device.model.clone(),
        default_layer: kb.default_layer,
        lighting_mode: lighting.then_some(kb.mode),
        palette_rgbw: lighting.then(|| table(Table::Palette).as_chunks::<4>().0.to_vec()),
        settings: kb
            .scalars
            .iter()
            .filter(|s| kb.supports_setting(&s.name))
            .map(|s| (s.name.clone(), s.value))
            .collect(),
        layers,
        tables: Tables {
            multi_actions: trim_padding(
                &words(table(Table::MultiActions)),
                defaults.multi_actions(),
            ),
            chords: trim_padding(&words(table(Table::Chords)), defaults.chords()),
            macros: trim_padding(table(Table::Macros), defaults.macros()),
        },
    };
    toml::to_string(&backup)
        .map(String::into_bytes)
        .map_err(|e| format!("Cannot create a backup. {e}"))
}

pub(super) fn decode(kb: &Keyboard, bytes: &[u8]) -> Result<Model, String> {
    if bytes.len() > 256 * 1024 {
        return Err("This file is too large for a keyboard backup.".into());
    }
    let raw = std::str::from_utf8(bytes).map_err(|_| "Choose a KeyHoarder TOML backup.")?;
    let file: Backup =
        toml::from_str(raw).map_err(|e| format!("Invalid TOML backup. {}", e.message()))?;
    if file.format_version != 1 || file.vendor != kb.device.vendor || file.model != kb.device.model
    {
        return Err("Choose a KeyHoarder backup for this keyboard model.".into());
    }
    let size = |id: Table| kb.tables[id as usize].len();
    let table = &file.tables;
    let lighting = kb.layout.is_none_or(|b| b.features.lighting);
    let colours = if lighting { size(Table::Colors) } else { 0 };
    if file.layers.len() != kb.layer_names.len()
        || (usize::from(file.default_layer) >= file.layers.len() && file.default_layer != 0x7e)
        || file.settings.len()
            != kb
                .scalars
                .iter()
                .filter(|s| kb.supports_setting(&s.name))
                .count()
        || file.lighting_mode.is_some() != lighting
        || file.palette_rgbw.as_ref().map(|p| p.len() * 4) != lighting.then(|| size(Table::Palette))
        || table.multi_actions.len() * 2 > size(Table::MultiActions)
        || table.chords.len() * 2 > size(Table::Chords)
        || table.macros.len() > size(Table::Macros)
        || file.layers.iter().any(|l| {
            l.keys.len() != kb.positions() || l.colours.len() * file.layers.len() != colours
        })
    {
        return Err("The backup does not match this keyboard’s layout or settings.".into());
    }
    let mut model = Model::default();
    for (i, s) in kb.scalars.iter().enumerate() {
        let value = if kb.supports_setting(&s.name) {
            *file
                .settings
                .get(&s.name)
                .ok_or_else(|| format!("Missing setting for {}.", s.name))?
        } else {
            s.value
        };
        if !(s.min..=s.max).contains(&value) || model.set_scalar(i, value).is_err() {
            return Err(format!("Missing or invalid setting for {}.", s.name));
        }
    }
    model.set_keyscan(kb.keyscan);
    model.set_default_layer(file.default_layer.into());
    if let (Some(mode), Some(palette)) = (file.lighting_mode, file.palette_rgbw) {
        model.set_mode(mode).map_err(|_| "Invalid lighting mode.")?;
        model
            .set_palette(0, palette.as_flattened())
            .map_err(|_| "Invalid palette.")?;
    }
    model
        .set_multi_actions(0, &table.multi_actions)
        .map_err(|_| "Invalid multi actions.")?;
    model
        .set_chord_words(0, &table.chords)
        .map_err(|_| "Invalid chords.")?;
    model
        .set_macros(0, &table.macros)
        .map_err(|_| "Invalid macros.")?;
    for (i, layer) in file.layers.iter().enumerate() {
        model
            .set_layer_name(i, &layer.name)
            .map_err(|_| "Invalid layer name.")?;
        model
            .set_keys(i * kb.positions(), &layer.keys)
            .map_err(|_| "Invalid keymap.")?;
        model
            .set_colors(i * layer.colours.len(), &layer.colours)
            .map_err(|_| "Invalid layer colours.")?;
    }
    while model.remap_step() {}
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{State, Tone};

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
                for (name, value) in [("led.speed", 175), ("led.fade", 1350)] {
                    let i = state.ready().unwrap().scalar(name).unwrap().0;
                    state.set_scalar(i, value);
                }
            }
            let kb = state.ready().unwrap();
            let bytes = encode(kb).unwrap();
            let contents = std::str::from_utf8(&bytes).unwrap();
            assert!(!contents.contains("keyscan"));
            for field in ["wireless.rf.power", "wireless.rf.channelHop"] {
                assert_eq!(contents.contains(field), board.features.wireless);
            }
            assert_eq!(
                contents.contains("brightnessUG"),
                board.features.lighting && !board.strips.is_empty()
            );
            for field in ["lighting_mode", "palette_rgbw", "led.speed", "colours"] {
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
        file.model = "voyager".into();
        reject(toml::to_string(&file).unwrap().into_bytes());
        file.model = "defy".into();
        file.settings.insert("led.speed".into(), 0);
        reject(toml::to_string(&file).unwrap().into_bytes());
        file.settings.insert("led.speed".into(), 100);
        file.layers[0].keys.pop();
        reject(toml::to_string(&file).unwrap().into_bytes());
    }
}
