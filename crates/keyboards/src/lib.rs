#![no_std]
#![forbid(unsafe_code)]

//! Every keyboard described by a `keyboard.toml` under `keyboards/<vendor>/<model>/`, validated
//! and turned into constants at build time. Adding a directory with a manifest adds a keyboard.

#[cfg(feature = "permissions")]
extern crate std;
#[cfg(feature = "permissions")]
pub mod udev;

mod bluetooth;
pub use bluetooth::Advertisement;

pub const VERSION: &str = env!("KEYHOARDER_VERSION");

/// Tagged so a vendor version in the same telemetry field cannot look like a release.
pub const fn component_version([major, minor, patch]: [u64; 3]) -> u32 {
    assert!(major <= 15 && minor <= 255 && patch <= 65535);
    0xa000_0000 | (major as u32) << 24 | (minor as u32) << 16 | patch as u32
}

pub fn component_parts(raw: u32) -> Option<[u64; 3]> {
    let [tag, minor, high, low] = raw.to_be_bytes();
    (tag >> 4 == 0xa).then_some([
        u64::from(tag & 15),
        u64::from(minor),
        u64::from(u16::from_be_bytes([high, low])),
    ])
}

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
    pub battery_settings: bool,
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
pub struct FirstInstall {
    pub driver: InstallDriver,
    pub loader_usb: [u16; 2],
    pub description: &'static str,
    pub hardware: &'static str,
}

pub use hardware_profiles::{
    BatteryReading, Build, Controller, Display, DisplayMode, InstallDriver, Loader, Mcu, Part,
    Permission, Report, Shield, nice_nano, zsa_stm32f303,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Component {
    pub part: &'static Part,
    pub artifact: &'static str,
}

/// A firmware binary built for one controller of a keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Firmware {
    pub board: &'static str,
    pub controller: Controller,
    pub shield: Option<Shield>,
    pub display: Option<Display>,
    pub display_mode: DisplayMode,
    pub artifact: &'static str,
    pub first_install: Option<FirstInstall>,
    pub components: &'static [Component],
}

impl Firmware {
    pub fn images(&self) -> impl Iterator<Item = &'static Component> {
        self.components
            .iter()
            .enumerate()
            .filter_map(|(index, component)| {
                (!self.components[..index]
                    .iter()
                    .any(|prior| prior.artifact == component.artifact))
                .then_some(component)
            })
    }
    pub fn artifacts(&self) -> impl Iterator<Item = &'static str> {
        self.images().map(|c| c.artifact)
    }

    pub const fn target(&self) -> &'static str {
        self.controller.mcu().target()
    }
    pub const fn package(&self) -> &'static str {
        self.controller.package()
    }
    pub fn features(&self) -> &'static [&'static str] {
        self.controller.features(self.board, self.display)
    }
    pub const fn paired_uf2(&self) -> bool {
        self.controller.paired_uf2()
    }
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
    pub aliases: &'static [(&'static str, bool)],
    pub demo: bool,
    pub vendor: &'static str,
    pub brand: &'static str,
    pub model: &'static str,
    #[cfg(not(target_os = "none"))]
    pub directory: &'static str,
    pub name: &'static str,
    pub experimental: bool,
    pub display_name: &'static str,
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
    pub fn battery_reading(&self) -> BatteryReading {
        self.firmware
            .first()
            .map(|f| f.controller.battery_reading())
            .unwrap_or_default()
    }

    pub fn screen_mode(&self) -> Option<DisplayMode> {
        self.firmware
            .iter()
            .find(|f| f.controller.supports_screens())
            .map(|f| f.display_mode)
    }

    pub fn features_for(&self, model: &str) -> Features {
        let mut f = self.features;
        if self.aliases.contains(&(model, true)) {
            f.bluetooth = false;
            f.battery = false;
            f.battery_settings = false;
        }
        f
    }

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
        .filter(|f| f.first_install.is_some() || f.paired_uf2())
        .flat_map(Firmware::artifacts)
}

pub fn demo() -> &'static Keyboard {
    ALL.iter().find(|b| b.demo).unwrap_or(&ALL[0])
}

pub fn usb_candidates(id: (u16, u16)) -> impl Iterator<Item = &'static Keyboard> {
    ALL.iter()
        .filter(move |b| !b.firmware.is_empty() && (b.usb_vendor, b.usb_product) == id)
}

pub fn find_usb(id: (u16, u16)) -> Option<&'static Keyboard> {
    let mut matches = usb_candidates(id);
    let board = matches.next()?;
    matches.next().is_none().then_some(board)
}

pub fn find(vendor: &str, model: &str) -> Option<&'static Keyboard> {
    ALL.iter().find(|k| {
        k.vendor == vendor && (k.model == model || k.aliases.iter().any(|a| a.0 == model))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_versions_preserve_the_release_number_and_ignore_vendor_versions() {
        for parts in [VERSION_PARTS, [0, 1, 49], [1, 23, 4567], [15, 255, 65535]] {
            assert_eq!(component_parts(component_version(parts)), Some(parts));
        }
        for raw in [0, 0x0206_0000, u32::MAX] {
            assert_eq!(component_parts(raw), None);
        }
    }

    #[test]
    fn wired_defy_shares_the_layout_but_not_the_radio_or_installer() {
        if BOARD.vendor == "example" {
            return;
        }
        let wired = find("dygma", "defy-wired").unwrap();
        let wireless = find("dygma", "defy").unwrap();
        assert_eq!(wireless.directory, "defy-wireless");
        assert!(wireless.macros.is_empty() && wired.macros.is_empty());
        assert_eq!(find_usb((0x35ef, 0x0010)), Some(wired));
        assert_eq!(find_usb((0x35ef, 0x0012)), Some(wireless));
        assert_eq!(wired.display_name, "Dygma Defy Wired");
        assert_eq!(wireless.display_name, "Dygma Defy Wireless");
        assert_eq!(wireless.name, "Dygma Defy");
        assert_eq!(wired.keys, wireless.keys);
        assert_eq!(wired.strips, wireless.strips);
        assert_eq!(wired.leds, 178);
        assert!(wired.white && wired.features.split);
        assert!(!wired.features.wireless && !wired.features.battery);
        assert_eq!(wired.firmware.len(), 1);
        let firmware = &wired.firmware[0];
        assert_eq!(firmware.target(), "thumbv6m-none-eabi");
        assert!(wired.experimental && !wireless.experimental);
        let install = firmware.first_install.unwrap();
        assert_eq!(install.driver, InstallDriver::FocusUf2);
        assert_eq!(firmware.artifacts().nth(1), Some("dygma-defy-wired-halves"));
        assert!(install_artifacts().any(|name| name == firmware.artifact));
        assert_eq!(wired.layers.len(), wireless.layers.len());
        for (index, slots) in [(0, 72..74), (1, 1..6)] {
            let mut layer = wireless.layers[index];
            let mut keys = layer.keys.to_vec();
            assert!(keys[slots.clone()].iter().all(|&key| key != 0));
            keys[slots].fill(0);
            let wired_layer = wired.layers[index];
            assert_eq!(wired_layer.keys, keys);
            layer.keys = wired_layer.keys;
            assert_eq!(wired_layer, layer);
        }
        assert_eq!(wired.layers[2..], wireless.layers[2..]);
    }

    #[test]
    fn the_registry_resolves_the_selected_board_and_its_capabilities() {
        assert_eq!(find(BOARD.vendor, BOARD.model), Some(&BOARD));
        if BOARD.vendor == "example" {
            assert_eq!(ALL, &[BOARD]);
            if BOARD.model == "large-matrix" {
                assert_eq!(BOARD.positions(), 128);
                assert_eq!(BOARD.factory_code(127), 11);
            } else {
                assert_eq!(BOARD.positions(), 48);
            }
            if BOARD.model == "corne-42" {
                assert_eq!(BOARD.keys.len(), 42);
                assert_eq!(BOARD.firmware[0].display_mode, DisplayMode::Dark);
                assert_eq!(BOARD.firmware[1].display_mode, DisplayMode::Light);
                assert_eq!(install_artifacts().count(), 2);
                assert!(
                    BOARD
                        .firmware
                        .iter()
                        .all(|f| f.shield == Some(Shield::Corne6)
                            && f.display == Some(Display::NiceView)
                            && f.features().contains(&"nice-view"))
                );
            } else {
                let features = BOARD.features;
                assert!(!features.split && !features.lighting);
                assert_eq!(install_artifacts().count(), 0);
            }
        }
        for board in ALL {
            let features = board.features;
            assert_eq!(features.wireless, features.bluetooth || features.rf);
            if !board.firmware.is_empty() {
                assert!(usb_candidates((board.usb_vendor, board.usb_product)).any(|b| b == board));
            }
        }
    }
}
