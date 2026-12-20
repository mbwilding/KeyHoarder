//! Everything read from a connected keyboard.

use crate::model::{
    combos::{self, Combo},
    keycode,
    macros::{self, Macro},
    superkeys::{self, Superkey},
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
    pub superkeys: Vec<Superkey>,
    pub macros: Vec<Macro>,
    pub combos: Vec<Combo>,
    pub scalars: Vec<Scalar>,
    pub mode: u8,
    pub layer_names: Vec<String>,
    pub only_custom: bool,
    pub default_layer: u8,
    pub keyscan: u8,
    pub active_layer: Option<u8>,
    /// Keys held down as the keyboard last reported them, one bit per matrix position.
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
            superkeys: Vec::new(),
            macros: Vec::new(),
            combos: Vec::new(),
            mode: 0,
            only_custom: false,
            default_layer: 0,
            keyscan: 0,
            active_layer: None,
            held: [0; config_protocol::KEY_BYTES],
            sides: None,
            save: None,
            dirty: false,
        }
    }

    pub fn words(&self, table: Table) -> Vec<u16> {
        crate::model::words(&self.tables[table as usize])
    }

    /// Decodes the raw tables into the editors' form.
    pub fn decode(&mut self) {
        self.keys = self.words(Table::Keys);
        self.superkeys = superkeys::parse(&self.words(Table::Superkeys));
        self.macros = macros::parse(&self.tables[Table::Macros as usize]);
        self.combos = combos::parse(&self.words(Table::Combos));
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

    /// The colour a layer lights the key at a matrix position with, as red, green and blue.
    /// `None` when the key has no LED or the layer leaves it dark.
    pub fn led_color(&self, layer: u8, index: usize) -> Option<[u8; 3]> {
        let layout = self.layout?;
        let key = layout.keys.iter().find(|k| layout.index(k) == index)?;
        let led = usize::from(layer) * usize::from(layout.leds) + usize::from(key.led?);
        let entry = usize::from(*self.tables[5].get(led)?);
        let &[r, g, b, w] = self.tables[4].as_chunks::<4>().0.get(entry)?;
        let lit = [r, g, b].map(|c| c.saturating_add(w));
        (lit != [0; 3]).then_some(lit)
    }

    /// Whether the keyboard last reported the key at a matrix position as held.
    pub fn is_held(&self, index: usize) -> bool {
        self.held
            .get(index / 8)
            .is_some_and(|byte| byte & (1 << (index % 8)) != 0)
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

    pub fn superkey_capacity(&self) -> usize {
        // The firmware resolves this many Superkeys.
        superkeys::capacity(self.tables[Table::Superkeys as usize].len() / 2).min(70)
    }

    pub fn combo_capacity(&self) -> usize {
        combos::capacity(self.tables[Table::Combos as usize].len() / 2)
    }

    /// The legend drawn for a key code.
    pub fn legend(&self, code: u16) -> keycode::Legend {
        keycode::describe(code)
    }
}
