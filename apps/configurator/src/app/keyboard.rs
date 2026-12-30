//! Everything read from a connected keyboard.

use crate::model::{
    chords::{self, Chord},
    keycode,
    macros::{self, Macro},
    multi_actions::{self, MultiAction},
};
use config_client::Device;
use config_protocol::{SaveState, Side, Table};

use keyboard_settings::{Field, Model, Settings};

pub struct Keyboard {
    pub device: Device,
    pub firmware_status: super::FirmwareStatus,
    pub releases: firmware_installer::components::Versions,
    /// Physical layout from the keyboard's manifest, when this build knows the model.
    pub layout: Option<&'static keyboards::Keyboard>,
    /// Raw tables in protocol order, filled while loading and kept for backups.
    pub tables: [Vec<u8>; 6],
    pub(super) colour_preview: Option<(u8, [u8; 4])>,
    pub(super) brightness_preview: Option<(u16, u16)>,
    pub keys: Vec<u16>,
    pub multi_actions: Vec<MultiAction>,
    pub macros: Vec<Macro>,
    pub chords: Vec<Chord>,
    pub fields: Vec<Option<Field>>,
    pub settings: Settings,
    pub screens: Option<keyboard_screens::Screens>,
    pub mode: u8,
    pub layer_names: Vec<String>,
    pub default_layer: u8,
    pub keyscan: u8,
    pub active_layer: Option<u8>,
    /// Raw row bitmap from the most recent live key event.
    pub held: [u8; config_protocol::KEY_BYTES],
    pub sides: Option<[Side; 2]>,
    pub millivolts: [u16; 2],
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
            fields: Vec::with_capacity(usize::from(device.scalars)),
            settings: Settings::default(),
            layer_names: vec![String::new(); layers],
            device,
            firmware_status: super::FirmwareStatus::default(),
            releases: Default::default(),
            layout,
            tables,
            colour_preview: None,
            brightness_preview: None,
            keys: Vec::new(),
            multi_actions: Vec::new(),
            macros: Vec::new(),
            chords: Vec::new(),
            screens: None,
            mode: 0,
            default_layer: 0,
            keyscan: 0,
            active_layer: None,
            held: [0; config_protocol::KEY_BYTES],
            sides: None,
            millivolts: [0; 2],
            save: None,
            dirty: false,
        }
    }

    pub fn features(&self) -> keyboards::Features {
        self.layout
            .map(|layout| layout.features_for(&self.device.model))
            .unwrap_or_default()
    }

    pub fn supports_setting(&self, field: Field) -> bool {
        self.fields.contains(&Some(field))
            && self.layout.is_some_and(|layout| {
                field.supported(&keyboards::Keyboard {
                    features: self.features(),
                    ..*layout
                })
            })
    }

    pub fn supports_effect(&self, mode: u8) -> bool {
        self.features().supports_effect(mode)
            && (!matches!(mode, 1..=3) || self.supports_setting(Field::AnimationSpeed))
    }

    pub fn has_battery(&self) -> bool {
        self.features().battery
    }

    pub fn battery_sides(&self) -> Option<&[Side]> {
        let features = self.features();
        if !features.battery {
            return None;
        }
        let count = if features.split { 2 } else { 1 };
        Some(&self.sides.as_ref()?[..count])
    }

    pub fn words(&self, table: Table) -> Vec<u16> {
        crate::model::words(&self.tables[table as usize])
    }

    pub(super) fn model(&self) -> Option<Model> {
        self.layout.map(Model::for_board)
    }

    pub(super) fn decode_record(&self, bytes: &[u8]) -> Result<Model, ()> {
        let mut model = self.model().ok_or(())?;
        model.load_record(bytes).map_err(|_| ())?;
        Ok(model)
    }

    /// Decodes the raw tables into the editors' form.
    pub(super) fn load_record(&mut self, bytes: &[u8]) -> Result<(), ()> {
        let model = self.decode_record(bytes)?;
        for table in config_client::TABLES {
            let index = table as usize;
            let data = config_client::model::table_data(&model, table);
            let len = self.tables[index].len();
            self.tables[index].copy_from_slice(data.get(..len).ok_or(())?);
        }
        self.settings = *model.settings();
        self.screens = model.screens;
        self.mode = model.mode();
        self.keyscan = model.keyscan();
        self.default_layer = model.default_layer().try_into().map_err(|_| ())?;
        for (i, name) in self.layer_names.iter_mut().enumerate() {
            *name = model.layer_name(i).ok_or(())?.into();
        }
        Ok(())
    }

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
        if let Some((index, rgbw)) = self.colour_preview
            && entry == index
        {
            return super::colour::preview(rgbw);
        }
        super::colour::preview(self.palette_entry(entry).unwrap_or_default())
    }

    /// Whether the keyboard last reported the key at a matrix position as held.
    pub fn is_held(&self, index: usize) -> bool {
        config_protocol::key_bit(self.device.rows, self.device.columns, index)
            .is_some_and(|(byte, mask)| self.held[byte] & mask != 0)
    }

    pub fn unused_layer(&self, layer: u8) -> bool {
        let Some(board) = self.layout else {
            return false;
        };
        let i = usize::from(layer);
        let blank = board.blank_color();
        i >= board.layers.len()
            && self.active_layer != Some(layer)
            && self.default_layer != layer
            && self.layer_names.get(i).is_some_and(String::is_empty)
            && !self.chords.iter().any(|chord| chord.layer == layer)
            && (0..self.positions()).all(|pos| self.key(layer, pos) == keycode::NO_KEY)
            && (!board.features.lighting
                || (0..board.leds).all(|led| self.led_entry(layer, led) == Some(blank)))
    }

    pub fn layer_title(&self, layer: u8) -> String {
        match self.layer_names.get(usize::from(layer)) {
            Some(name) if !name.is_empty() => name.clone(),
            _ => tr!("keyboard.layer_layer", layer = u16::from(layer) + 1),
        }
    }

    pub fn macro_capacity(&self) -> usize {
        self.tables[Table::Macros as usize].len()
    }

    pub fn multi_action_capacity(&self) -> usize {
        // The firmware resolves this many multi-action keys.
        multi_actions::capacity(self.tables[Table::MultiActions as usize].len() / 2)
            .min(hid_reports::names::MULTI_ACTION_SLOTS)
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
