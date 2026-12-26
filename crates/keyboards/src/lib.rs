#![no_std]
#![forbid(unsafe_code)]

//! Every keyboard described by a `keyboard.toml` under `keyboards/<vendor>/<model>/`, validated
//! and turned into constants at build time. Adding a directory with a manifest adds a keyboard.

mod bluetooth;
pub use bluetooth::Advertisement;

pub const VERSION: &str = env!("KEYHOARDER_VERSION");

#[derive(Debug, PartialEq, Eq)]
pub struct Special {
    pub code: u16,
    pub top: &'static str,
    pub label: &'static str,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Wiring<const N: usize> {
    pub positions: [(u8, u8); N],
    pub switches: [[u8; 2]; N],
    pub rgb: Option<[[u8; 3]; N]>,
}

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
    /// Clockwise degrees relative to the key face, including any mirroring.
    pub legend_angle: f32,
    /// The key's LED in a layer's color map.
    pub led: Option<u16>,
    /// Keycap outline in key units from the top left of the key's box, before rotation.
    /// Empty for a rectangle.
    pub shape: &'static [[f32; 2]],
}

/// What the Configurator offers for a keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features {
    pub animations: bool,
    pub audio: bool,
    pub battery: bool,
    pub bluetooth: bool,
    pub caps_word: bool,
    pub chords: bool,
    pub lighting: bool,
    pub macros: bool,
    pub mouse: bool,
    pub multi: bool,
    pub rf: bool,
    pub split: bool,
    pub wireless: bool,
}

impl Features {
    pub const fn supports_effect(self, mode: u8) -> bool {
        match mode {
            0 => true,
            1..=3 => self.lighting && self.animations,
            4..=8 => self.lighting,
            9 => self.lighting && self.battery,
            10 => self.lighting && self.bluetooth,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallDriver {
    FocusN2,
    Stm32Dfu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstInstall {
    pub driver: InstallDriver,
    pub scanner_artifact: Option<&'static str>,
    pub loader_usb: [u16; 2],
    pub description: &'static str,
    pub hardware: &'static str,
}

/// A firmware binary built for one controller of a keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firmware {
    pub board: &'static str,
    pub package: &'static str,
    pub artifact: &'static str,
    pub first_install: Option<FirstInstall>,
    pub target: &'static str,
    pub features: &'static [&'static str],
}

/// A run of LEDs under no key, such as underglow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub name: &'static str,
    /// Index of its first LED in a layer's color map.
    pub first: u16,
    pub count: u16,
    /// Where each LED is drawn, as a line between two points in key units; empty or one per LED.
    pub segments: &'static [[f32; 4]],
    /// Closed path through LED centres in address order.
    pub outline: &'static [[f32; 2]],
    pub bends: &'static [(u16, f32, f32)],
}

/// A factory layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    pub while_held: Option<[u8; 2]>,
    pub name: &'static str,
    /// One key code per matrix position.
    pub keys: &'static [u16],
    /// One palette entry per LED.
    pub colors: &'static [u8],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyboard {
    /// Directory names under `keyboards/`, as the firmware reports them.
    pub vendor: &'static str,
    pub brand: &'static str,
    pub model: &'static str,
    pub name: &'static str,
    pub flash_instructions: &'static str,
    pub usb_vendor: u16,
    pub usb_product: u16,
    /// The USB manufacturer string.
    pub usb_manufacturer: &'static str,
    pub rows: u8,
    pub columns: u8,
    /// Extent of the layout in key units, rotated corners included.
    pub width: f32,
    pub mirrored: bool,
    pub height: f32,
    pub features: Features,
    pub firmware: &'static [Firmware],
    /// Entries in one layer's color map.
    pub leds: u16,
    /// Whether the LEDs have a white channel beside red, green and blue.
    pub white: bool,
    pub presets: [[u8; 3]; 3],
    /// Factory colours as red, green, blue and white.
    pub palette: &'static [[u8; 4]],
    pub strips: &'static [Strip],
    pub macros: &'static [u8],
    pub multi_actions: &'static [[u16; 5]],
    pub layers: &'static [Layer],
    pub keys: &'static [Key],
}

impl Keyboard {
    pub const fn factory_macros(&self) -> [u8; 2048] {
        let mut bytes = [0; 2048];
        bytes
            .split_at_mut(self.macros.len())
            .0
            .copy_from_slice(self.macros);
        bytes
    }

    pub const fn factory_multi_actions(&self) -> [u16; 774] {
        let mut table = [0; 774];
        let mut i = 0;
        while i < self.multi_actions.len() {
            let mut j = 0;
            while j < 5 {
                table[i * 6 + j] = self.multi_actions[i][j];
                j += 1;
            }
            i += 1;
        }
        table
    }

    pub fn usb_product_name(&self) -> &'static str {
        self.name
            .strip_prefix(self.usb_manufacturer)
            .and_then(|name| name.strip_prefix(' '))
            .filter(|name| !name.is_empty())
            .unwrap_or(self.name)
    }

    /// Matrix positions per layer.
    pub const fn positions(&self) -> usize {
        self.rows as usize * self.columns as usize
    }

    /// The key's index into a layer of the keymap.
    pub const fn index(&self, key: &Key) -> usize {
        key.row as usize * self.columns as usize + key.column as usize
    }

    /// The factory key code at an index counted across the factory layers, or no key past
    /// them.
    pub const fn factory_code(&self, index: usize) -> u16 {
        let positions = self.positions();
        if index / positions < self.layers.len() {
            self.layers[index / positions].keys[index % positions]
        } else {
            0
        }
    }

    pub const fn blank_color(&self) -> u8 {
        let mut i = 0;
        while i < self.palette.len() {
            if matches!(self.palette[i], [0, 0, 0, 0]) {
                return i as u8;
            }
            i += 1;
        }
        0
    }

    /// The factory palette entry of an LED at an index counted across the factory layers.
    pub const fn factory_color(&self, index: usize) -> u8 {
        let leds = self.leds as usize;
        if leds != 0 && index / leds < self.layers.len() {
            self.layers[index / leds].colors[index % leds]
        } else {
            self.blank_color()
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/keyboards.rs"));

pub fn install_artifacts() -> impl Iterator<Item = &'static str> {
    ALL.iter()
        .flat_map(|k| k.firmware)
        .filter_map(|f| Some((f.artifact, f.first_install?.scanner_artifact)))
        .flat_map(|(controller, scanner)| core::iter::once(controller).chain(scanner))
}

/// Layouts without a firmware target may use a USB identity shared by unrelated devices.
pub fn find_usb(id: (u16, u16)) -> Option<&'static Keyboard> {
    ALL.iter()
        .find(|b| !b.firmware.is_empty() && (b.usb_vendor, b.usb_product) == id)
}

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
        assert_eq!(defy.usb_product_name(), "Defy");
        assert_eq!((defy.usb_manufacturer, defy.name), ("Dygma", "Dygma Defy"));
        assert_eq!((defy.positions(), defy.keys.len()), (80, 70));
        assert_eq!(defy.index(&defy.keys[69]), 79);
        assert!(defy.features.battery && defy.features.wireless && defy.features.chords);
        assert!(!find("zsa", "voyager").unwrap().features.battery);
        assert_eq!(defy.firmware[0].board, "neuron-wireless");
        assert_eq!(defy.firmware[0].features, ["device"]);
        assert_eq!(
            (defy.leds, defy.palette.len(), defy.strips.len()),
            (178, 16, 3)
        );
        assert_eq!((defy.keys[0].led, defy.keys[69].led), (Some(0), Some(62)));
        assert_eq!(defy.layers[1].name, "Navigation");
        assert_eq!(
            (defy.factory_code(0), defy.factory_code(76)),
            (0x29, 0xc00a)
        );
        assert_eq!(defy.factory_code(160), 0x35);
        assert_eq!(
            (defy.factory_color(70), defy.factory_color(178 + 70)),
            (4, 3)
        );
        assert_eq!(defy.factory_color(2 * 178), 4);
        assert_eq!(defy.palette[defy.factory_color(3 * 178) as usize], [0; 4]);
        assert_eq!(*defy, DYGMA_DEFY);
        assert!(find("dygma", "raise").is_none());
    }
}
