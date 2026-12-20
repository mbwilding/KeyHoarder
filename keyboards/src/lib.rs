#![no_std]
#![forbid(unsafe_code)]

//! Every keyboard described by a `keyboard.toml` under `keyboards/<vendor>/<model>/`, validated
//! and turned into constants at build time. Adding a directory with a manifest adds a keyboard.

/// One physical key, in key units from the top left of the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub row: u8,
    pub column: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Degrees clockwise about the key centre.
    pub r: f32,
    /// Keycap outline in key units from the top left of the key's box, before rotation.
    /// Empty for a rectangle.
    pub shape: &'static [[f32; 2]],
}

/// What the Configurator offers for a keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    pub macros: bool,
    pub superkeys: bool,
    pub combos: bool,
    pub mouse_keys: bool,
    pub lighting: bool,
    pub wireless: bool,
    pub split: bool,
}

/// A firmware binary built for one controller of a keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firmware {
    pub board: &'static str,
    pub package: &'static str,
    pub target: &'static str,
    pub features: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyboard {
    /// Directory names under `keyboards/`, as the firmware reports them.
    pub vendor: &'static str,
    pub model: &'static str,
    pub name: &'static str,
    pub usb_vendor: u16,
    pub usb_product: u16,
    pub rows: u8,
    pub columns: u8,
    /// Extent of the layout in key units, rotated corners included.
    pub width: f32,
    pub height: f32,
    pub features: Features,
    pub firmware: &'static [Firmware],
    pub keys: &'static [Key],
}

impl Keyboard {
    /// Matrix positions per layer.
    pub const fn positions(&self) -> usize {
        self.rows as usize * self.columns as usize
    }

    /// The key's index into a layer of the keymap.
    pub const fn index(&self, key: &Key) -> usize {
        key.row as usize * self.columns as usize + key.column as usize
    }
}

include!(concat!(env!("OUT_DIR"), "/keyboards.rs"));

pub fn find(vendor: &str, model: &str) -> Option<&'static Keyboard> {
    ALL.iter().find(|k| k.vendor == vendor && k.model == model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defy_is_registered() {
        let defy = find("dygma", "defy").unwrap();
        assert_eq!(defy.name, "Dygma Defy");
        assert_eq!((defy.usb_vendor, defy.usb_product), (0x35ef, 0x0012));
        assert_eq!((defy.positions(), defy.keys.len()), (80, 70));
        assert_eq!(defy.index(&defy.keys[69]), 79);
        assert!(defy.features.wireless && defy.features.combos);
        assert_eq!(defy.firmware[0].board, "neuron-wireless");
        assert_eq!(defy.firmware[0].features, ["device"]);
        assert_eq!(*defy, DYGMA_DEFY);
        assert!(find("dygma", "raise").is_none());
    }
}
