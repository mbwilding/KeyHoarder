//! Everything read from a connected keyboard.

use crate::model::{
    chords::{self, Chord},
    keycode,
    macros::{self, Macro},
    multi_actions::{self, MultiAction},
};
use config_client::Device;
use config_protocol::{SaveState, Side, Table};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scalar {
    pub name: String,
    pub min: u16,
    pub max: u16,
    pub value: u16,
}

pub struct Keyboard {
    pub device: Device,
    /// Physical layout from the keyboard's manifest, when this build knows the model.
    pub layout: Option<&'static keyboards::Keyboard>,
    /// Raw tables in protocol order, filled while loading and kept for backups.
    pub tables: [Vec<u8>; 6],
    pub keys: Vec<u16>,
    pub multi_actions: Vec<MultiAction>,
    pub macros: Vec<Macro>,
    pub chords: Vec<Chord>,
    pub scalars: Vec<Scalar>,
    pub mode: u8,
    pub layer_names: Vec<String>,
    pub default_layer: u8,
    pub keyscan: u8,
    pub active_layer: Option<u8>,
    /// Raw row bitmap from the most recent live key event.
    pub held: [u8; config_protocol::KEY_BYTES],
    pub sides: Option<[Side; 2]>,
    pub save: Option<SaveState>,
    /// Live edits not yet saved to flash.
    pub dirty: bool,
}

impl Keyboard {
    pub fn new(device: Device) -> Self {
        let layout = keyboards::find(&device.vendor, &device.model);
        let layers = usize::from(device.layers);
        let tables = core::array::from_fn(|i| vec![0; usize::from(device.tables[i])]);
        Self {
            scalars: vec![
                Scalar {
                    name: String::new(),
                    min: 0,
                    max: 0,
                    value: 0,
                };
                usize::from(device.scalars)
            ],
            layer_names: vec![String::new(); layers],
            device,
            layout,
            tables,
            keys: Vec::new(),
            multi_actions: Vec::new(),
            macros: Vec::new(),
            chords: Vec::new(),
            mode: 0,
            default_layer: 0,
            keyscan: 0,
            active_layer: None,
            held: [0; config_protocol::KEY_BYTES],
            sides: None,
            save: None,
            dirty: false,
        }
    }

    pub fn features(&self) -> keyboards::Features {
        self.layout
            .map(|layout| layout.features)
            .unwrap_or_default()
    }

    pub fn supports_setting(&self, name: &str) -> bool {
        use crate::model::settings::{Section::*, find};
        let (Some(layout), Some(setting)) = (self.layout, find(name)) else {
            return true;
        };
        let f = layout.features;
        if name.starts_with("led.brightnessUG") && layout.strips.is_empty() {
            return false;
        }
        match setting.section {
            TapHold => f.multi,
            Mouse => f.mouse,
            Chords => f.chords,
            Wired | Lighting => f.lighting,
            Wireless => f.lighting && f.wireless,
            Radio => f.wireless,
            Battery => f.battery,
            CapsWord | AutoShift => true,
        }
    }

    pub fn has_battery(&self) -> bool {
        self.features().battery
    }

    pub fn has_radio(&self) -> bool {
        self.features().wireless
    }

    pub fn battery_sides(&self) -> Option<&[Side]> {
        let features = self.layout?.features;
        if !features.battery {
            return None;
        }
        let count = if features.split { 2 } else { 1 };
        Some(&self.sides.as_ref()?[..count])
    }

    pub fn words(&self, table: Table) -> Vec<u16> {
        crate::model::words(&self.tables[table as usize])
    }

    /// Decodes the raw tables into the editors' form.
    pub fn decode(&mut self) {
        self.keys = self.words(Table::Keys);
        self.multi_actions = multi_actions::parse(&self.words(Table::MultiActions));
        self.macros = macros::parse(&self.tables[Table::Macros as usize]);
        self.chords = chords::parse(&self.words(Table::Chords));
    }

    /// Matrix positions per layer.
    pub fn positions(&self) -> usize {
        usize::from(self.device.rows) * usize::from(self.device.columns)
    }

    pub fn layers(&self) -> u8 {
        self.device.layers
    }

    pub fn key(&self, layer: u8, index: usize) -> u16 {
        self.keys
            .get(usize::from(layer) * self.positions() + index)
            .copied()
            .unwrap_or(0)
    }

    pub fn key_led(&self, index: usize) -> Option<u16> {
        let layout = self.layout.filter(|l| l.features.lighting)?;
        layout.keys.iter().find(|k| layout.index(k) == index)?.led
    }

    /// The color a layer lights the key at a matrix position with, as red, green and blue.
    /// `None` when the key has no LED or the layer leaves it dark.
    pub fn led_color(&self, layer: u8, index: usize) -> Option<[u8; 3]> {
        let lit = self.shown(self.led_entry(layer, self.key_led(index)?)?);
        (lit != [0; 3]).then_some(lit)
    }

    /// LEDs in one layer's color map.
    pub fn leds(&self) -> usize {
        self.layout.map_or(0, |l| usize::from(l.leds))
    }

    /// The palette entry a layer gives an LED.
    pub fn led_entry(&self, layer: u8, led: u16) -> Option<u8> {
        let at = usize::from(layer) * self.leds() + usize::from(led);
        (usize::from(led) < self.leds())
            .then(|| self.tables[5].get(at).copied())
            .flatten()
    }

    /// A palette entry as red, green, blue and white.
    pub fn palette_entry(&self, entry: u8) -> Option<[u8; 4]> {
        self.tables[4]
            .as_chunks::<4>()
            .0
            .get(usize::from(entry))
            .copied()
    }

    /// Whether the LEDs have a white channel.
    pub fn white(&self) -> bool {
        self.layout.is_none_or(|l| l.white)
    }

    pub fn palette_len(&self) -> usize {
        self.tables[4].len() / 4
    }

    /// A palette entry as drawn on screen, with the white LED folded into the color.
    pub fn shown(&self, entry: u8) -> [u8; 3] {
        let [r, g, b, w] = self.palette_entry(entry).unwrap_or_default();
        [r, g, b].map(|c| c.saturating_add(w))
    }

    /// Whether the keyboard last reported the key at a matrix position as held.
    pub fn is_held(&self, index: usize) -> bool {
        config_protocol::key_bit(self.device.rows, self.device.columns, index)
            .is_some_and(|(byte, mask)| self.held[byte] & mask != 0)
    }

    pub fn layer_title(&self, layer: u8) -> String {
        match self.layer_names.get(usize::from(layer)) {
            Some(name) if !name.is_empty() => name.clone(),
            _ => format!("Layer {}", u16::from(layer) + 1),
        }
    }

    pub fn scalar(&self, name: &str) -> Option<(usize, &Scalar)> {
        self.scalars
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == name)
    }

    pub fn macro_capacity(&self) -> usize {
        self.tables[Table::Macros as usize].len()
    }

    pub fn multi_action_capacity(&self) -> usize {
        // The firmware resolves this many multi-action keys.
        multi_actions::capacity(self.tables[Table::MultiActions as usize].len() / 2).min(70)
    }

    pub fn chord_capacity(&self) -> usize {
        chords::capacity(self.tables[Table::Chords as usize].len() / 2)
    }

    /// The legend drawn for a key code.
    pub fn legend(&self, code: u16) -> keycode::Legend {
        match keycode::decode(code) {
            keycode::Action::MultiAction(_) => keycode::describe_actions(self.slots(code)),
            _ => keycode::describe(code),
        }
    }

    /// What a key code does per action: tap, hold, tap then hold, double tap, double tap then
    /// hold, with 0 for none. A tap-hold code and a multi-action entry read the same way.
    pub fn slots(&self, code: u16) -> [u16; 5] {
        use keycode::Action;
        let none = [keycode::NO_KEY; 5];
        match keycode::decode(code) {
            Action::MultiAction(n) => {
                self.multi_actions
                    .get(usize::from(n))
                    .map_or(none, |entry| {
                        entry.map(|c| {
                            if c == multi_actions::NONE {
                                keycode::NO_KEY
                            } else {
                                c
                            }
                        })
                    })
            }
            Action::TapHoldModifier { modifier, usage } => {
                let hold = u16::from(keycode::FIRST_MODIFIER + (modifier & 7));
                [u16::from(usage), hold, 0, 0, 0]
            }
            Action::TapHoldLayer { layer, usage } => [
                u16::from(usage),
                keycode::LAYER_SHIFT + u16::from(layer),
                0,
                0,
                0,
            ],
            _ => [code, 0, 0, 0, 0],
        }
    }

    /// How many keys on any layer hold this code.
    pub fn uses(&self, code: u16) -> usize {
        self.keys.iter().filter(|&&k| k == code).count()
    }
}
