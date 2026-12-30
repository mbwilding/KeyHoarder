#![forbid(unsafe_code)]

//! The `keyboard.toml` schema. Each keyboard under `keyboards/<vendor>/<model>/` describes its
//! identity, matrix, physical key layout, lighting and factory layers once, for the firmware
//! and the Configurator.

pub use hardware_profiles::{Controller, Display, DisplayMode, InstallDriver, Loader, Shield};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;

pub mod catalogue;

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub keyboard: Identity,
    pub usb: Usb,
    pub matrix: Matrix,
    /// What the Configurator offers for this keyboard.
    pub features: Features,
    /// Firmware binaries built for this keyboard, one per controller.
    #[serde(default)]
    pub firmware: Vec<Firmware>,
    /// Named keycap outlines for keys that are not rectangles. Points are in key units from the
    /// top left of the key's own box, before its rotation.
    #[serde(default)]
    pub shapes: BTreeMap<String, Vec<[f32; 2]>>,
    #[serde(default)]
    pub legend_angles: BTreeMap<String, f32>,
    pub layout: Layout,
    #[serde(default)]
    pub preview: BTreeMap<String, Preview>,
    /// The LEDs a layer's color map addresses and the factory palette.
    #[serde(default)]
    pub leds: Leds,
    #[serde(default)]
    pub macros: Vec<u8>,
    /// Factory layers, first layer first.
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub unassigned: Vec<Assignment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Assignment {
    Code(u16),
    Name(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variant {
    schema: u32,
    layout_from: String,
    keyboard: Identity,
    usb: Usb,
    features: Features,
    #[serde(default)]
    firmware: Vec<Firmware>,
    #[serde(default)]
    unassigned: Vec<Assignment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub code: u16,
    pub top: String,
    pub label: String,
    pub description: String,
}

/// A keyboard's LEDs. A layer's color map has `count` entries and each picks a palette color.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Leds {
    pub count: u16,
    /// Whether the LEDs have a white channel beside red, green and blue.
    pub white: bool,
    /// Factory colors as `#rrggbb` or `#rrggbbww`.
    pub palette: Vec<String>,
    pub presets: Option<[[u8; 3]; 3]>,
    /// LEDs that sit under no key, such as underglow.
    pub strips: Vec<Strip>,
}

/// A run of LEDs under no key.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strip {
    pub name: String,
    /// Index of its first LED in a layer's color map.
    pub first: u16,
    pub count: u16,
    /// Where each LED is drawn, as a line from `[x, y]` to `[x, y]` in key units. Empty to
    /// leave the strip off the drawing, otherwise one per LED.
    #[serde(default)]
    pub segments: Vec<[f32; 4]>,
    #[serde(default)]
    pub outline: Vec<[f32; 2]>,
    /// Extra path points as (preceding LED offset, x, y), in wiring order.
    #[serde(default)]
    pub bends: Vec<(u16, f32, f32)>,
    pub mirror: Option<Mirror>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mirror {
    pub first: u16,
    pub axis: Option<f32>,
}

/// One factory layer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub name: String,
    #[serde(default)]
    pub while_held: Option<[u8; 2]>,
    /// One key name per switch or per matrix column, one row per line. See
    /// `hid_reports::names::code` for the names.
    pub keys: String,
    #[serde(default)]
    pub colors: Colors,
}

/// The palette entries a factory layer lights its LEDs with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Colors {
    pub keys: KeyColors,
    /// One palette entry or a string of hexadecimal indices per strip.
    pub strips: Vec<KeyColors>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum KeyColors {
    /// Every key takes this palette entry.
    All(u8),
    /// Hexadecimal palette entries laid out like the layer's keys.
    Each(String),
}

impl Default for KeyColors {
    fn default() -> Self {
        Self::All(0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Features {
    pub animations: bool,
    pub audio: bool,
    pub battery: bool,
    pub battery_settings: Option<bool>,
    pub bluetooth: bool,
    pub caps_word: bool,
    pub chords: bool,
    pub lighting: bool,
    pub macros: bool,
    pub mouse: bool,
    pub multi: bool,
    pub rf: bool,
    pub split: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstInstall {
    pub driver: Option<InstallDriver>,
    pub loader_usb: [u16; 2],
    pub description: String,
    pub hardware: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firmware {
    /// The board name the firmware reports.
    pub board: String,
    pub controller: Controller,
    pub shield: Option<Shield>,
    pub display: Option<Display>,
    pub display_mode: Option<DisplayMode>,
    pub artifact: Option<String>,
    pub first_install: Option<FirstInstall>,
}

impl Firmware {
    pub fn artifact(&self) -> &str {
        self.artifact
            .as_deref()
            .unwrap_or(self.controller.package())
    }

    pub fn components(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.controller
            .parts()
            .iter()
            .enumerate()
            .filter_map(|(index, part)| {
                if part.report == hardware_profiles::Report::Board && part.id != self.board {
                    return None;
                }
                let name = match part.rename {
                    Some((replace, suffix)) => {
                        format!("{}{suffix}", self.artifact().strip_suffix(replace)?)
                    }
                    None => self.artifact().to_owned(),
                };
                Some((index, name))
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alias {
    pub model: String,
    #[serde(default)]
    pub usb_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    #[serde(default)]
    pub demo: bool,
    #[serde(default)]
    pub aliases: Vec<Alias>,
    /// Directory names under `keyboards/`.
    pub vendor: String,
    pub model: String,
    pub device_model: Option<String>,
    pub name: Option<String>,
    pub flash_instructions: String,
    #[serde(default)]
    pub experimental: bool,
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usb {
    pub vendor_id: u16,
    pub product_id: u16,
    /// The manufacturer string. The product string is the keyboard's name.
    pub manufacturer: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    pub rows: u8,
    pub columns: u8,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(default)]
    pub mirror: bool,
    pub keys: Vec<Key>,
}

fn one() -> f32 {
    1.0
}

/// One physical key, in key units from the top left of the layout.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    /// Matrix position as `[row, column]`.
    pub at: [u8; 2],
    pub x: f32,
    pub y: f32,
    #[serde(default = "one")]
    pub w: f32,
    #[serde(default = "one")]
    pub h: f32,
    /// Degrees clockwise about the key centre.
    #[serde(default)]
    pub r: f32,
    /// Name of an outline in `[shapes]`. A key without one is a rectangle.
    #[serde(default)]
    pub shape: Option<String>,
    /// Mirrors the outline left to right, for the other half of a split keyboard.
    #[serde(default)]
    pub flip: bool,
    /// Index of the LED under the key in a layer's color map.
    #[serde(default)]
    pub led: Option<u16>,
    pub right_led: Option<u16>,
    /// Switch coordinates and RGB channels local to one half.
    pub switch: Option<[u8; 2]>,
    pub rgb: Option<[u8; 3]>,
}

#[derive(Debug)]
pub enum Error {
    Parse(toml::de::Error),
    Schema(u32),
    LayoutSource(String),
    Unassigned(String),
    Empty,
    OutsideMatrix([u8; 2]),
    Duplicate([u8; 2]),
    Wiring([u8; 2]),
    Artifact(String),
    Hardware(String),
    MissingDisplay(String),
    Installer(String),
    Mirror,
    Shape([u8; 2]),
    UnknownShape([u8; 2]),
    Outline(String),
    Led(u16),
    Palette(String),
    Macros,
    Strip(String),
    Preview(String),
    LayerPair(String),
    Grid { layer: String, what: &'static str },
    Cell { layer: String, cell: String },
    NoKey { layer: String, at: [u8; 2] },
    Color { layer: String, entry: u8 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "{e}"),
            Self::Schema(v) => write!(f, "schema {v} is not supported, expected {SCHEMA}"),
            Self::LayoutSource(model) => write!(f, "invalid or missing sibling layout {model:?}"),
            Self::Unassigned(name) => write!(f, "unknown key in unassigned: {name:?}"),
            Self::Empty => f.write_str("the matrix or the layout is empty"),
            Self::OutsideMatrix(at) => write!(f, "key {at:?} is outside the matrix"),
            Self::Mirror => f.write_str(
                "mirrored layouts need left keys only, paired LED indices and an even column count",
            ),
            Self::Wiring(at) => write!(
                f,
                "key {at:?} needs a unique switch and, for RGB wiring, unique channels and a consecutive LED index"
            ),
            Self::Hardware(board) => {
                write!(
                    f,
                    "incompatible controller, shield, display or matrix for {board}"
                )
            }
            Self::MissingDisplay(board) => write!(f, "display_mode requires a display on {board}"),
            Self::Installer(board) => write!(f, "invalid first install profile for {board}"),
            Self::Artifact(name) => write!(f, "invalid firmware artifact {name:?}"),
            Self::Duplicate(at) => write!(f, "key {at:?} appears twice"),
            Self::Shape(at) => write!(f, "key {at:?} has an invalid position or size"),
            Self::UnknownShape(at) => write!(f, "key {at:?} names a shape that is not defined"),
            Self::Outline(name) => write!(f, "shape {name:?} needs three or more finite points"),
            Self::Led(led) => write!(f, "LED {led} is outside the LED count or used twice"),
            Self::Palette(color) => {
                write!(f, "palette color {color:?} is not #rrggbb or #rrggbbww")
            }
            Self::Macros => f.write_str("invalid factory macro table"),
            Self::Strip(name) => write!(
                f,
                "strip {name:?} has an invalid LED range, drawing or mirror"
            ),
            Self::Preview(name) => write!(f, "invalid or conflicting preview action {name:?}"),
            Self::LayerPair(name) => write!(
                f,
                "layer {name:?} needs two distinct earlier layers in while_held"
            ),
            Self::Grid { layer, what } => write!(
                f,
                "layer {layer:?}: {what} need one entry per physical key or per matrix column on each row"
            ),
            Self::Cell { layer, cell } => write!(f, "layer {layer:?}: {cell:?} is not a key name"),
            Self::NoKey { layer, at } => write!(
                f,
                "layer {layer:?}: position {at:?} has no key in the layout, so it must be __"
            ),
            Self::Color { layer, entry } => {
                write!(
                    f,
                    "layer {layer:?}: palette entry {entry} is not in the palette"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

fn title(id: &str) -> String {
    id.split(['-', '_'])
        .filter_map(|word| {
            let mut chars = word.chars();
            Some(format!(
                "{}{}",
                chars.next()?.to_uppercase(),
                chars.as_str()
            ))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn multi_action(cell: &str) -> Option<[u16; 5]> {
    use hid_reports::names::code;
    if !cell.contains('/') || code(cell).is_some() {
        return None;
    }
    let mut actions = [1; 5];
    for (i, name) in cell.split('/').enumerate() {
        *actions.get_mut(i)? = code(name)?;
    }
    Some(actions)
}

impl Manifest {
    pub fn brand(&self) -> String {
        let vendor = &self.keyboard.vendor;
        self.usb
            .manufacturer
            .split_whitespace()
            .next()
            .filter(|word| word.eq_ignore_ascii_case(vendor) && *word == word.to_ascii_uppercase())
            .map_or_else(|| title(vendor), str::to_owned)
    }

    pub fn device_model(&self) -> &str {
        self.keyboard
            .device_model
            .as_deref()
            .unwrap_or(&self.keyboard.model)
    }

    pub fn name(&self) -> String {
        self.keyboard
            .name
            .clone()
            .unwrap_or_else(|| format!("{} {}", self.brand(), title(self.device_model())))
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut manifest: Self = toml::from_str(text).map_err(Error::Parse)?;
        manifest.resolve_mirrors()?;
        if manifest.leds.count == 0 && manifest.leds.strips.is_empty() {
            let count = manifest
                .layout
                .keys
                .iter()
                .filter(|k| k.led.is_some())
                .count();
            manifest.leds.count = count.try_into().map_err(|_| Error::Led(u16::MAX))?;
        }
        manifest.resolve_artifacts();
        manifest.validate()?;
        Ok(manifest)
    }

    /// A variant shares the matrix, geometry, lighting and factory layers of a sibling model.
    pub fn parse_with_layout(
        text: &str,
        sibling: impl FnOnce(&str) -> Option<String>,
    ) -> Result<Self, Error> {
        let Ok(variant) = toml::from_str::<Variant>(text) else {
            return Self::parse(text);
        };
        let model = variant.layout_from;
        if model.is_empty()
            || !model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::LayoutSource(model));
        }
        let source = sibling(&model).ok_or_else(|| Error::LayoutSource(model.clone()))?;
        let base = Self::parse(&source)?;
        if base.keyboard.vendor != variant.keyboard.vendor || base.keyboard.model != model {
            return Err(Error::LayoutSource(model));
        }
        let mut manifest = Self {
            schema: variant.schema,
            keyboard: variant.keyboard,
            usb: variant.usb,
            features: variant.features,
            firmware: variant.firmware,
            unassigned: variant.unassigned,
            ..base
        };
        manifest.resolve_artifacts();
        manifest.validate()?;
        Ok(manifest)
    }

    fn mirror_keys(&mut self) -> Result<Option<f32>, Error> {
        if !self.layout.mirror {
            if self.layout.keys.iter().any(|key| key.right_led.is_some()) {
                return Err(Error::Mirror);
            }
            return Ok(None);
        }
        const SPLIT_GAP: u8 = 1;
        let columns = self.matrix.columns;
        let mut edge = 0.0_f32;
        for key in &self.layout.keys {
            if !columns.is_multiple_of(2)
                || key.at[1] >= columns / 2
                || key.led.is_some() != key.right_led.is_some()
            {
                return Err(Error::Mirror);
            }
            let corners = self.corners(key);
            let base = keycap_geometry::inset(&corners, keycap_geometry::GAP / 2.);
            let points = keycap_geometry::rounded(&base, keycap_geometry::BASE_RADIUS);
            for [x, _] in key.rotated(points) {
                edge = edge.max(x);
            }
        }
        let axis = edge + f32::from(SPLIT_GAP) / 2.;
        let keys = &mut self.layout.keys;
        for i in 0..keys.len() {
            let mut key = keys[i].clone();
            key.at[1] = columns - 1 - key.at[1];
            key.x = 2. * axis - key.x - key.w;
            key.r = -key.r;
            key.flip = !key.flip;
            key.led = key.right_led.take();
            keys.push(key);
        }
        keys.sort_by_key(|key| key.at);
        Ok(Some(axis))
    }

    fn resolve_mirrors(&mut self) -> Result<(), Error> {
        let layout_axis = self.mirror_keys()?;
        let strips = &mut self.leds.strips;
        for i in 0..strips.len() {
            let strip = &strips[i];
            let Some(mirror) = &strip.mirror else {
                continue;
            };
            let axis = match (layout_axis, mirror.axis) {
                (Some(axis), None) | (None, Some(axis)) if axis.is_finite() => axis,
                _ => return Err(Error::Strip(strip.name.clone())),
            };
            let source = strips
                .iter()
                .find(|s| s.first == mirror.first && s.mirror.is_none());
            let Some(source) = source.filter(|s| {
                !s.outline.is_empty()
                    && s.count == strip.count
                    && strip.outline.is_empty()
                    && strip.bends.is_empty()
            }) else {
                return Err(Error::Strip(strip.name.clone()));
            };
            let bends = source
                .bends
                .iter()
                .map(|&(at, x, y)| (at, 2.0 * axis - x, y))
                .collect();
            strips[i].outline = source
                .outline
                .iter()
                .map(|[x, y]| [2.0 * axis - x, *y])
                .collect();
            strips[i].bends = bends;
        }
        Ok(())
    }

    fn resolve_artifacts(&mut self) {
        let id = format!("{}-{}", self.keyboard.vendor, self.device_model());
        for f in &mut self.firmware {
            if f.artifact.is_none() && (f.first_install.is_some() || f.controller.paired_uf2()) {
                let suffix = f
                    .controller
                    .installer()
                    .and_then(|profile| profile.alternate_suffix);
                f.artifact = Some(match suffix {
                    Some(s) => format!("{id}{s}"),
                    None => format!("{id}-{}", f.board),
                });
            }
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.schema != SCHEMA {
            return Err(Error::Schema(self.schema));
        }
        if self.matrix.rows == 0 || self.matrix.columns == 0 || self.layout.keys.is_empty() {
            return Err(Error::Empty);
        }
        let model = format!("{}-{}", self.keyboard.vendor, self.device_model());
        for firmware in &self.firmware {
            if firmware.display_mode.is_some() && firmware.display.is_none() {
                return Err(Error::MissingDisplay(firmware.board.clone()));
            }
            if !firmware.controller.supports(
                &firmware.board,
                firmware.shield,
                firmware.display,
                [self.matrix.rows, self.matrix.columns],
            ) || self
                .firmware
                .iter()
                .filter(|f| f.board == firmware.board)
                .count()
                != 1
                || self
                    .firmware
                    .iter()
                    .any(|f| f.shield != firmware.shield || f.controller != firmware.controller)
            {
                return Err(Error::Hardware(firmware.board.clone()));
            }
            if let Some(shield) = firmware.shield {
                if self.firmware.len() != 2
                    || !self.features.split
                    || !self.features.bluetooth
                    || !self.features.battery
                    || !shield.fits(self.layout.keys.iter().map(|key| key.at))
                {
                    return Err(Error::Hardware(firmware.board.clone()));
                }
                if firmware.artifact() != format!("{model}-{}", firmware.board) {
                    return Err(Error::Artifact(firmware.artifact().into()));
                }
            }
            let name = firmware.artifact();
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err(Error::Artifact(name.into()));
            }
            if let Some(install) = &firmware.first_install {
                let Some(profile) = firmware.controller.installer() else {
                    return Err(Error::Installer(firmware.board.clone()));
                };
                if name != format!("{model}-{}", firmware.board)
                    && !profile
                        .alternate_suffix
                        .is_some_and(|suffix| name.strip_prefix(&model) == Some(suffix))
                {
                    return Err(Error::Artifact(name.into()));
                }
                let compatible =
                    install.driver.is_none_or(|driver| driver == profile.driver)
                        && profile
                            .split_rf
                            .is_none_or(|rf| self.features.split && self.features.rf == rf)
                        && firmware.controller.parts().iter().all(|part| {
                            part.rename.is_none_or(|(suffix, _)| name.ends_with(suffix))
                        });
                if !compatible
                    || install.hardware.trim().is_empty()
                    || install.description.trim().is_empty()
                    || install.loader_usb.contains(&0)
                    || install.loader_usb == [self.usb.vendor_id, self.usb.product_id]
                {
                    return Err(Error::Installer(firmware.board.clone()));
                }
            }
        }
        for (name, points) in &self.shapes {
            if points.len() < 3 || points.iter().flatten().any(|v| !v.is_finite()) {
                return Err(Error::Outline(name.clone()));
            }
        }
        for (name, degrees) in &self.legend_angles {
            if !self.shapes.contains_key(name) || !degrees.is_finite() {
                return Err(Error::Outline(name.clone()));
            }
        }
        let keys = &self.layout.keys;
        let wired = keys
            .iter()
            .any(|key| key.switch.is_some() || key.rgb.is_some());
        let rgb_wiring =
            self.features.lighting || keys.iter().any(|k| k.led.is_some() || k.rgb.is_some());
        let mut switches = std::collections::BTreeSet::new();
        let mut channels = std::collections::BTreeSet::new();
        let mut seen = vec![false; self.positions()];
        for key in keys {
            if wired {
                let half = self.layout.mirror && key.at[1] >= self.matrix.columns / 2;
                let switch = key.switch.ok_or(Error::Wiring(key.at))?;
                if !switches.insert((half, switch)) {
                    return Err(Error::Wiring(key.at));
                }
                if rgb_wiring {
                    let (Some(rgb), Some(led)) = (key.rgb, key.led) else {
                        return Err(Error::Wiring(key.at));
                    };
                    if usize::from(led) >= keys.len()
                        || rgb.iter().any(|c| !channels.insert((half, *c)))
                    {
                        return Err(Error::Wiring(key.at));
                    }
                }
            }
            let [row, column] = key.at;
            if row >= self.matrix.rows || column >= self.matrix.columns {
                return Err(Error::OutsideMatrix(key.at));
            }
            let finite = [key.x, key.y, key.w, key.h, key.r]
                .iter()
                .all(|v| v.is_finite());
            if !finite || key.x < 0.0 || key.y < 0.0 || key.w <= 0.0 || key.h <= 0.0 {
                return Err(Error::Shape(key.at));
            }
            if key
                .shape
                .as_ref()
                .is_some_and(|n| !self.shapes.contains_key(n))
            {
                return Err(Error::UnknownShape(key.at));
            }
            let index = self.index(key);
            if std::mem::replace(&mut seen[index], true) {
                return Err(Error::Duplicate(key.at));
            }
        }
        let mut lit = vec![false; usize::from(self.leds.count)];
        let mut light = |led: u16| match lit.get_mut(usize::from(led)) {
            Some(used) if !*used => {
                *used = true;
                Ok(())
            }
            _ => Err(Error::Led(led)),
        };
        for led in self.layout.keys.iter().filter_map(|k| k.led) {
            light(led)?;
        }
        for strip in &self.leds.strips {
            let end = strip.first.checked_add(strip.count);
            let drawn = strip.segments.len();
            if strip
                .bends
                .windows(2)
                .any(|w| w[0].0 > w[1].0 || w[0] == w[1])
                || strip.bends.iter().any(|&(at, x, y)| {
                    let i = usize::from(at);
                    let points = &strip.outline;
                    i >= points.len()
                        || !x.is_finite()
                        || !y.is_finite()
                        || points[i] == [x, y]
                        || points[(i + 1) % points.len()] == [x, y]
                })
            {
                return Err(Error::Strip(strip.name.clone()));
            }
            let points = &strip.outline;
            if !points.is_empty()
                && (drawn != 0
                    || points.len() < 3
                    || points.len() != usize::from(strip.count)
                    || points.iter().flatten().any(|n| !n.is_finite())
                    || points.iter().enumerate().any(|(i, p)| {
                        *p == points[(i + 1) % points.len()] || *p == points[(i + 2) % points.len()]
                    }))
            {
                return Err(Error::Strip(strip.name.clone()));
            }
            if strip.count == 0
                || end.is_none_or(|end| end > self.leds.count)
                || (drawn != 0 && drawn != usize::from(strip.count))
            {
                return Err(Error::Strip(strip.name.clone()));
            }
            for led in strip.first..strip.first + strip.count {
                light(led)?;
            }
        }
        let mut codes = std::collections::BTreeSet::new();
        for (name, action) in &self.preview {
            if name.is_empty()
                || name.contains(char::is_whitespace)
                || hid_reports::names::code(name).is_some()
                || !(0xf000..=0xfeff).contains(&action.code)
                || action.code <= hid_reports::names::BOOTLOADER
                || hid_reports::names::bluetooth_action(action.code).is_some()
                || !codes.insert(action.code)
            {
                return Err(Error::Preview(name.clone()));
            }
        }
        self.palette()?;
        for item in &self.unassigned {
            if let Assignment::Name(name) = item
                && self.code(name).is_none()
            {
                return Err(Error::Unassigned(name.clone()));
            }
        }
        if !self.macros.is_empty()
            && (!self.features.macros
                || self.macros.len() > 2048
                || !self.macros.ends_with(&[0, 0]))
        {
            return Err(Error::Macros);
        }
        for layer in 0..self.layers.len() {
            if let Some([a, b]) = self.layers[layer].while_held
                && (a == b || a.min(b) == 0 || usize::from(a.max(b)) > layer)
            {
                return Err(Error::LayerPair(self.layers[layer].name.clone()));
            }
            self.layer_keys(layer)?;
            self.layer_colors(layer)?;
        }
        Ok(())
    }

    /// The factory palette as red, green, blue and white bytes.
    pub fn palette(&self) -> Result<Vec<[u8; 4]>, Error> {
        self.leds
            .palette
            .iter()
            .map(|text| {
                let bad = || Error::Palette(text.clone());
                let hex = text.strip_prefix('#').ok_or_else(bad)?;
                if !matches!(hex.len(), 6 | 8) || !hex.is_ascii() {
                    return Err(bad());
                }
                let mut color = [0; 4];
                for (out, i) in color.iter_mut().zip((0..hex.len()).step_by(2)) {
                    *out = u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad())?;
                }
                Ok(color)
            })
            .collect()
    }

    fn grid<'a>(
        &self,
        layer: &Layer,
        text: &'a str,
        what: &'static str,
    ) -> Result<Vec<&'a str>, Error> {
        let columns = usize::from(self.matrix.columns);
        let mut rows = text.lines().filter(|line| !line.trim().is_empty());
        let mut grid = vec!["__"; self.positions()];
        let invalid = || Error::Grid {
            layer: layer.name.clone(),
            what,
        };
        for (row, cells) in grid.chunks_mut(columns).enumerate() {
            let mut values = rows.next().ok_or_else(invalid)?.split_whitespace();
            let full = values.clone().count() == columns;
            for (col, cell) in cells.iter_mut().enumerate() {
                if full
                    || self
                        .layout
                        .keys
                        .iter()
                        .any(|key| key.at == [row as u8, col as u8])
                {
                    *cell = values.next().ok_or_else(invalid)?;
                }
            }
            if values.next().is_some() {
                return Err(invalid());
            }
        }
        if rows.next().is_some() {
            return Err(invalid());
        }
        Ok(grid)
    }

    fn multi_binding(&self, cell: &str) -> Option<[u16; 5]> {
        Some(multi_action(cell)?.map(|code| self.binding(code)))
    }

    pub fn multi_actions(&self) -> Vec<[u16; 5]> {
        let mut actions = Vec::new();
        if self.features.multi {
            for cell in self.layers.iter().flat_map(|l| l.keys.split_whitespace()) {
                if let Some(entry) = self.multi_binding(cell)
                    && entry.iter().any(|&a| a > 1)
                    && !actions.contains(&entry)
                {
                    actions.push(entry);
                }
            }
        }
        actions
    }

    fn code(&self, name: &str) -> Option<u16> {
        hid_reports::names::code(name).or_else(|| self.preview.get(name).map(|a| a.code))
    }

    fn binding(&self, code: u16) -> u16 {
        use hid_reports::names::{BATTERY_LEVEL, NONE, bluetooth_action};
        if (bluetooth_action(code).is_some() && !self.features.bluetooth)
            || (code == BATTERY_LEVEL && !self.features.battery)
            || self.unassigned.iter().any(|item| match item {
                Assignment::Code(value) => *value == code,
                Assignment::Name(name) => self.code(name) == Some(code),
            })
        {
            NONE
        } else {
            code
        }
    }

    /// A factory layer as one key code per matrix position.
    pub fn layer_keys(&self, layer: usize) -> Result<Vec<u16>, Error> {
        let layer = &self.layers[layer];
        if layer.keys.trim() == "Trans" {
            return Ok(vec![
                self.binding(hid_reports::names::TRANSPARENT);
                self.positions()
            ]);
        }
        let actions = self.multi_actions();
        let mut keyed = vec![false; self.positions()];
        for key in &self.layout.keys {
            keyed[self.index(key)] = true;
        }
        let columns = usize::from(self.matrix.columns);
        self.grid(layer, &layer.keys, "keys")?
            .into_iter()
            .enumerate()
            .map(|(i, cell)| {
                let code = self
                    .code(cell)
                    .or_else(|| {
                        let entry = self.multi_binding(cell)?;
                        if entry.iter().all(|&a| a <= 1) {
                            return Some(0);
                        }
                        let at = actions.iter().position(|a| *a == entry)?;
                        (at < hid_reports::names::MULTI_ACTION_SLOTS)
                            .then_some(hid_reports::names::MULTI_ACTION + at as u16)
                    })
                    .ok_or_else(|| Error::Cell {
                        layer: layer.name.clone(),
                        cell: cell.into(),
                    })?;
                if !keyed[i]
                    && !matches!(
                        code,
                        hid_reports::names::NONE | hid_reports::names::TRANSPARENT
                    )
                {
                    return Err(Error::NoKey {
                        layer: layer.name.clone(),
                        at: [(i / columns) as u8, (i % columns) as u8],
                    });
                }
                Ok(self.binding(code))
            })
            .collect()
    }

    /// A factory layer's color map: one palette entry per LED.
    pub fn layer_colors(&self, layer: usize) -> Result<Vec<u8>, Error> {
        let layer = &self.layers[layer];
        let entry = |entry: u8| {
            if usize::from(entry) < self.leds.palette.len() {
                Ok(entry)
            } else {
                Err(Error::Color {
                    layer: layer.name.clone(),
                    entry,
                })
            }
        };
        let mut map = vec![0; usize::from(self.leds.count)];
        let each = match &layer.colors.keys {
            KeyColors::All(_) => None,
            KeyColors::Each(text) => Some(self.grid(layer, text, "colors")?),
        };
        for key in &self.layout.keys {
            let Some(led) = key.led else { continue };
            let value = match (&layer.colors.keys, &each) {
                (KeyColors::All(all), _) => *all,
                (_, Some(cells)) => {
                    let cell = cells[self.index(key)];
                    u8::from_str_radix(cell, 16).map_err(|_| Error::Cell {
                        layer: layer.name.clone(),
                        cell: cell.into(),
                    })?
                }
                _ => 0,
            };
            map[usize::from(led)] = entry(value)?;
        }
        if layer.colors.strips.len() > self.leds.strips.len() {
            return Err(Error::Grid {
                layer: layer.name.clone(),
                what: "strip colors",
            });
        }
        for (strip, colors) in self.leds.strips.iter().zip(&layer.colors.strips) {
            let first = usize::from(strip.first);
            let leds = &mut map[first..first + usize::from(strip.count)];
            match colors {
                KeyColors::All(value) => leds.fill(entry(*value)?),
                KeyColors::Each(text) => {
                    if text.len() != leds.len() || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(Error::Grid {
                            layer: layer.name.clone(),
                            what: "strip colors",
                        });
                    }
                    for (led, digit) in leds.iter_mut().zip(text.chars()) {
                        *led = entry(digit.to_digit(16).unwrap() as u8)?;
                    }
                }
            }
        }
        Ok(map)
    }

    /// Matrix positions per layer.
    pub fn positions(&self) -> usize {
        usize::from(self.matrix.rows) * usize::from(self.matrix.columns)
    }

    /// The key's index into a layer of the keymap.
    pub fn index(&self, key: &Key) -> usize {
        usize::from(key.at[0]) * usize::from(self.matrix.columns) + usize::from(key.at[1])
    }

    pub fn legend_angle(&self, key: &Key) -> f32 {
        let Some(&angle) = key
            .shape
            .as_ref()
            .and_then(|name| self.legend_angles.get(name))
        else {
            return 0.;
        };
        if key.flip { -angle } else { angle }
    }

    /// The key's outline in key units from the top left of its box, mirrored when the key asks
    /// for it. Empty for a rectangular key.
    pub fn outline(&self, key: &Key) -> Vec<[f32; 2]> {
        let Some(points) = key.shape.as_ref().and_then(|n| self.shapes.get(n)) else {
            return Vec::new();
        };
        if key.flip {
            points.iter().rev().map(|&[x, y]| [key.w - x, y]).collect()
        } else {
            points.clone()
        }
    }

    fn corners(&self, key: &Key) -> Vec<[f32; 2]> {
        let points = self.outline(key);
        if points.is_empty() {
            vec![[0., 0.], [key.w, 0.], [key.w, key.h], [0., key.h]]
        } else {
            points
        }
    }

    pub fn polygon(&self, key: &Key) -> impl Iterator<Item = [f32; 2]> {
        key.rotated(self.corners(key))
    }

    /// Width and height of the layout in key units, including rotated corners.
    pub fn extent(&self) -> (f32, f32) {
        let mut extent = (0.0f32, 0.0f32);
        for key in &self.layout.keys {
            for [x, y] in self.polygon(key) {
                extent.0 = extent.0.max(x);
                extent.1 = extent.1.max(y);
            }
        }
        extent
    }
}

impl Key {
    fn rotated(&self, points: Vec<[f32; 2]>) -> impl Iterator<Item = [f32; 2]> {
        let (sin, cos) = self.r.to_radians().sin_cos();
        let (cx, cy) = (self.w / 2., self.h / 2.);
        points.into_iter().map(move |[x, y]| {
            let (dx, dy) = (x - cx, y - cy);
            [
                self.x + cx + dx * cos - dy * sin,
                self.y + cy + dx * sin + dy * cos,
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFY: &str = include_str!("../../../keyboards/dygma/defy-wireless/keyboard.toml");
    const DEFY_WIRED: &str = include_str!("../../../keyboards/dygma/defy-wired/keyboard.toml");
    const CORNE_MINI: &str = include_str!("../../../keyboards/foostan/corne-mini-36/keyboard.toml");
    const CORNE_42: &str =
        include_str!("../../../fixtures/keyboards/example/corne-42/keyboard.toml");
    const MOONLANDER: &str = include_str!("../../../keyboards/zsa/moonlander/keyboard.toml");
    const VOYAGER: &str = include_str!("../../../keyboards/zsa/voyager-classic/keyboard.toml");

    #[test]
    fn shared_layouts_filter_wireless_keys_by_capability_and_accept_named_exclusions() {
        use hid_reports::names::{BATTERY_LEVEL, BLUETOOTH_PAIRING, ONESHOT_LAYER};
        let variant = |source: &str| Manifest::parse_with_layout(source, |_| Some(DEFY.into()));
        let base = |source: &str| variant(source).unwrap().layer_keys(0).unwrap();
        assert_eq!(&base(DEFY_WIRED)[72..74], &[0, 0]);
        assert_eq!(
            &base(&DEFY_WIRED.replace("bluetooth = false", "bluetooth = true"))[72..74],
            &[BLUETOOTH_PAIRING, 0]
        );
        assert_eq!(
            &base(&DEFY_WIRED.replace("battery = false", "battery = true"))[72..74],
            &[0, BATTERY_LEVEL]
        );
        let exclusions = format!("unassigned = [\"Esc\", \"OSL(1)\", 0x1e]\n{DEFY_WIRED}");
        let keys = base(&exclusions);
        assert_eq!((keys[0], keys[1], keys[76]), (0, 0, 0));
        assert_eq!(base(DEFY_WIRED)[76], ONESHOT_LAYER + 1);
        assert!(matches!(
            variant(&exclusions.replace("Esc", "InvalidKey")),
            Err(Error::Unassigned(_))
        ));
        let named = Manifest::parse(&format!(
            "unassigned = [\"Battery\", \"Bluetooth\"]\n{DEFY}"
        ))
        .unwrap();
        assert_eq!(&named.layer_keys(0).unwrap()[72..74], &[0, 0]);
    }

    #[test]
    fn variants_only_resolve_a_sibling_of_the_same_vendor() {
        for model in ["", "../defy", "defy/other", "/tmp", ".."] {
            let text = DEFY_WIRED.replace(
                "layout_from = \"defy-wireless\"",
                &format!("layout_from = \"{model}\""),
            );
            assert!(matches!(
                Manifest::parse_with_layout(&text, |_| panic!("invalid source reached resolver")),
                Err(Error::LayoutSource(_))
            ));
        }
        for source in [
            None,
            Some(DEFY.replace("vendor = \"dygma\"", "vendor = \"other\"")),
            Some(DEFY.replace("model = \"defy-wireless\"", "model = \"other\"")),
            Some(DEFY_WIRED.to_owned()),
        ] {
            assert!(Manifest::parse_with_layout(DEFY_WIRED, |_| source).is_err());
        }
    }

    fn small(keys: &str) -> String {
        format!(
            "schema = 1\n[keyboard]\nvendor = \"v\"\nmodel = \"m\"\nflash_instructions = \"Press reset.\"\n[usb]\nvendor_id = 1\nproduct_id = 2\nmanufacturer = \"v\"\n[matrix]\nrows = 2\ncolumns = 2\n[features]\nanimations = false\naudio = false\nbattery = false\nbluetooth = false\ncaps_word = false\nchords = false\nlighting = false\nmacros = false\nmouse = false\nmulti = false\nrf = false\nsplit = false\n[layout]\nkeys = [{keys}]\n"
        )
    }

    #[test]
    fn feature_flags_are_explicit_booleans() {
        let text = small("{ at = [0, 1], x = 0, y = 0, switch = [0, 1] }");
        Manifest::parse(&text).unwrap();
        for replacement in ["", "caps_word = 1\n", "caps_word = \"true\"\n"] {
            assert!(Manifest::parse(&text.replace("caps_word = false\n", replacement)).is_err());
        }
    }

    #[test]
    fn host_bluetooth_and_rf_are_independent() {
        let text = small("{ at = [0, 1], x = 0, y = 0 }");
        for rf in [false, true] {
            for bluetooth in [false, true] {
                let text = text
                    .replace("rf = false", &format!("rf = {rf}"))
                    .replace("bluetooth = false", &format!("bluetooth = {bluetooth}"));
                let features = Manifest::parse(&text).unwrap().features;
                assert_eq!((features.rf, features.bluetooth), (rf, bluetooth));
                assert!(!features.battery);
            }
        }
    }

    #[test]
    fn switches_can_be_wired_without_lighting() {
        let text = small("{ at = [0, 1], x = 0, y = 0, switch = [0, 1] }");
        assert_eq!(Manifest::parse(&text).unwrap().leds.count, 0);
        let lit = text.replace("lighting = false", "lighting = true");
        assert!(matches!(Manifest::parse(&lit), Err(Error::Wiring(_))));
    }

    #[test]
    fn mirrored_wiring_is_unique_within_each_half() {
        let text = MOONLANDER;
        let m = Manifest::parse(text).unwrap();
        assert_eq!(usize::from(m.leds.count), m.layout.keys.len());
        let first = &m.layout.keys[0];
        let last = &m.layout.keys[13];
        assert_eq!(first.switch, last.switch);
        assert_eq!(first.rgb, last.rgb);
        for bad in [
            text.replacen("switch = [0, 0], ", "", 1),
            text.replacen("switch = [0, 0]", "switch = [0, 1]", 1),
            text.replacen("rgb = [33, 0, 49]", "rgb = [33, 0, 33]", 1),
        ] {
            assert!(matches!(Manifest::parse(&bad), Err(Error::Wiring(_))));
        }
    }

    #[test]
    fn mirrored_layouts_require_left_keys_and_paired_leds() {
        let left = small("{ at = [0, 0], x = 0.0, y = 0.0, r = 20.0 }");
        let pair = left.replace("[layout]", "[layout]\nmirror = true");
        let m = Manifest::parse(&pair).unwrap();
        let [a, b] = m.layout.keys.as_slice() else {
            panic!()
        };
        assert_eq!(b.at, [0, 1]);
        assert_eq!(b.r, -a.r);
        assert_eq!(b.y, a.y);
        for bad in [
            pair.replace("columns = 2", "columns = 3"),
            pair.replace("[0, 0]", "[0, 1]"),
            pair.replace("r = 20.0", "led = 0"),
            pair.replace("r = 20.0", "right_led = 0"),
            left.replace("r = 20.0", "right_led = 0"),
        ] {
            assert!(matches!(Manifest::parse(&bad), Err(Error::Mirror)));
        }
    }

    #[test]
    fn legend_angles_require_a_known_shape_and_finite_degrees() {
        let mut m = Manifest::parse(DEFY).unwrap();
        for (name, angle) in [("missing", 10.), ("thumb-upper-1", f32::NAN)] {
            m.legend_angles.insert(name.into(), angle);
            assert!(matches!(m.validate(), Err(Error::Outline(n)) if n == name));
            m.legend_angles.remove(name);
        }
    }

    #[test]
    fn defy_led_centres_mirror_in_wiring_order() {
        let m = Manifest::parse(DEFY).unwrap();
        let [left, right, controller] = m.leds.strips.as_slice() else {
            panic!()
        };
        assert_eq!((left.first, right.first), (70, 123));
        assert_eq!(left.outline[0], [5.5, 10.405]);
        assert_eq!(left.outline[8], [7.71, 6.125]);
        assert_eq!(left.outline[52], [4.835, 10.5]);
        assert_eq!(right.outline.len(), 53);
        let width = m.extent().0;
        for (i, &[x, y]) in left.outline.iter().enumerate() {
            assert_eq!(right.outline[i], [width - x, y]);
        }
        assert!(controller.outline.is_empty());
        assert!(!left.bends.is_empty());
        for (i, &(at, x, y)) in left.bends.iter().enumerate() {
            assert_eq!(right.bends[i], (at, width - x, y));
        }
    }

    #[test]
    fn finger_keys_are_one_unit_squares_on_a_staggered_grid() {
        for (source, first_column, row_lengths) in [
            (DEFY, 0, &[7, 7, 7, 6][..]),
            (DEFY_WIRED, 0, &[7, 7, 7, 6]),
            (CORNE_MINI, 1, &[5, 5, 5]),
            (MOONLANDER, 0, &[7, 7, 7, 6, 5]),
            (VOYAGER, 0, &[6, 6, 6, 6]),
        ] {
            let m = Manifest::parse_with_layout(source, |_| Some(DEFY.into())).unwrap();
            let width = m.extent().0;
            let key_at = |row, col| m.layout.keys.iter().find(|k| k.at == [row, col]).unwrap();
            for (row, &length) in row_lengths.iter().enumerate() {
                for i in 0..length {
                    let col = first_column + i;
                    let x = f32::from(i);
                    let y = key_at(0, col).y + row as f32;
                    for (column, x) in [(col, x), (m.matrix.columns - 1 - col, width - x - 1.)] {
                        let key = key_at(row as u8, column);
                        assert_eq!((key.w, key.h, key.r), (1., 1., 0.));
                        assert!(
                            (key.x - x).abs() < 0.00001 && (key.y - y).abs() < 0.00001,
                            "{} {:?} expected ({x}, {y}), got ({}, {})",
                            m.keyboard.model,
                            key.at,
                            key.x,
                            key.y
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn defy_notches_are_centred_on_the_highest_keys() {
        let m = Manifest::parse(DEFY).unwrap();
        for (strip, column) in m.leds.strips.iter().zip([3, 12]) {
            let key = m.layout.keys.iter().find(|k| k.at == [0, column]).unwrap();
            let centre = key.x + key.w / 2.;
            let points = strip
                .outline
                .iter()
                .copied()
                .chain(strip.bends.iter().map(|&(_, x, y)| [x, y]));
            let top = points.clone().map(|p| p[1]).reduce(f32::min).unwrap();
            let (left, right) = points
                .filter(|p| p[1] == top)
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), [x, _]| {
                    (l.min(x), r.max(x))
                });
            assert!((0.95..=1.1).contains(&((right - left) / key.w)));
            assert!((0.2..=0.25).contains(&(key.y - top)));
            assert!(((left + right) / 2. - centre).abs() < 0.00001);
        }
    }

    #[test]
    fn several_distinct_bends_can_follow_the_same_led_in_path_order() {
        let mut m = Manifest::parse(DEFY).unwrap();
        m.leds.strips[0].bends = vec![(18, 6.35, 0.48), (18, 6.19, 0.29), (19, 5.82, 0.02)];
        m.validate().unwrap();
        m.leds.strips[0].bends.swap(1, 2);
        assert!(matches!(m.validate(), Err(Error::Strip(_))));
        m.leds.strips[0].bends = vec![(18, 6.35, 0.48); 2];
        assert!(matches!(m.validate(), Err(Error::Strip(_))));
    }

    #[test]
    fn invalid_strip_mirrors_are_rejected() {
        for spec in ["first = 123", "first = 70, axis = nan", "first = 176"] {
            assert!(matches!(
                Manifest::parse(
                    &DEFY.replace("mirror = { first = 70 }", &format!("mirror = {{ {spec} }}"))
                ),
                Err(Error::Strip(_))
            ));
        }
    }

    #[test]
    fn names_come_from_the_ids() {
        let mut m = Manifest::parse(DEFY).unwrap();
        m.keyboard.device_model = None;
        m.keyboard.vendor = "foostan".into();
        m.keyboard.model = "corne-mini".into();
        m.usb.manufacturer = "ZMK Project".into();
        assert_eq!(m.name(), "Foostan Corne Mini");
        for (source, product, name) in [
            (MOONLANDER, 0x1969, "ZSA Moonlander"),
            (VOYAGER, 0x1977, "ZSA Voyager Classic"),
        ] {
            let board = Manifest::parse(source).unwrap();
            assert_eq!(board.usb.manufacturer, "ZSA Technology Labs");
            assert_eq!(
                (board.usb.vendor_id, board.usb.product_id),
                (0x3297, product)
            );
            assert_eq!(board.name(), name);
        }
        let mini = Manifest::parse(CORNE_MINI).unwrap();
        assert_eq!(mini.brand(), "Foostan");
        assert_eq!(mini.name(), "Corne Mini");
        assert_eq!(
            mini.keyboard.display_name.as_deref(),
            Some("Corne Mini (36 keys)")
        );
    }

    #[test]
    fn display_modes_default_to_dark_and_require_a_display() {
        let m = Manifest::parse(CORNE_42).unwrap();
        assert_eq!(
            m.firmware[0].display_mode.unwrap_or_default(),
            DisplayMode::Dark
        );
        assert_eq!(m.firmware[1].display_mode, Some(DisplayMode::Light));
        let parsed = |mode| Manifest::parse(&CORNE_42.replace("\"light\"", mode));
        assert_eq!(
            parsed("\"dark\"").unwrap().firmware[1].display_mode,
            Some(DisplayMode::Dark)
        );
        assert!(parsed("\"auto\"").is_err());
        let missing = CORNE_42.replace("display = \"nice-view\"", "");
        assert!(matches!(
            Manifest::parse(&missing),
            Err(Error::MissingDisplay(board)) if board == "right"
        ));
    }

    #[test]
    fn displays_are_optional_per_half_and_require_a_compatible_connector() {
        let source = CORNE_42.replace("display = \"nice-view\"\ndisplay_mode = \"light\"", "");
        let board = Manifest::parse(&source).unwrap();
        let [left, right] = board.firmware.as_slice() else {
            panic!()
        };
        assert_eq!(left.display, Some(Display::NiceView));
        assert_eq!(right.display, None);
        assert_eq!(
            left.controller.features(&left.board, left.display),
            ["device", "left", "nice-view"]
        );
        assert_eq!(
            right.controller.features(&right.board, right.display),
            ["device"]
        );
        assert!(Manifest::parse(&source.replace("nice-view", "unknown")).is_err());
        assert!(
            Manifest::parse(
                &VOYAGER.replace("[[firmware]]", "[[firmware]]\ndisplay = \"nice-view\"")
            )
            .is_err()
        );
    }

    #[test]
    fn corne_profiles_require_matching_halves_and_wiring() {
        for (source, width) in [(CORNE_42, 6), (CORNE_MINI, 5)] {
            let board = Manifest::parse(source).unwrap();
            for half in &board.firmware {
                assert_eq!(half.shield.unwrap().columns(), width);
                assert_eq!(half.controller.package(), "nice-nano-split");
                assert_eq!(half.controller.mcu(), hardware_profiles::Mcu::Nrf52840);
                assert_eq!(
                    half.controller
                        .features(&half.board, half.display)
                        .contains(&"left"),
                    half.board == "left"
                );
            }
        }
        for bad in [
            CORNE_MINI.replace("corne-5col", "corne-6col"),
            CORNE_MINI.replacen("corne-5col", "corne-6col", 1),
            CORNE_MINI.replace("nice-nano-v2", "neuron-wired"),
            CORNE_MINI.replace("board = \"right\"", "board = \"left\""),
            CORNE_MINI.replace("columns = 12", "columns = 10"),
            CORNE_MINI.replace("at = [0, 1]", "at = [0, 0]"),
            CORNE_MINI.replace("foostan-corne-mini-36-left", "foostan-corne-mini-36-right"),
            VOYAGER.replace("stm32f303-ignition", "stm32f303-rom-dfu"),
        ] {
            assert!(Manifest::parse(&bad).is_err());
        }
    }

    #[test]
    fn the_defy_manifest_is_valid() {
        let m = Manifest::parse(DEFY).unwrap();
        assert_eq!(
            (m.keyboard.vendor.as_str(), m.keyboard.model.as_str()),
            ("dygma", "defy-wireless")
        );
        assert_eq!(m.device_model(), "defy");
        assert_eq!((m.usb.vendor_id, m.usb.product_id), (0x35ef, 0x0012));
        assert_eq!(
            (m.usb.manufacturer.as_str(), m.name().as_str()),
            ("Dygma", "Dygma Defy")
        );
        assert_eq!(m.positions(), 80);
        assert_eq!(m.layout.keys.len(), 70);
        let thumbs = m.layout.keys.iter().filter(|k| k.at[0] == 4).count();
        assert_eq!(thumbs, 16);
        assert!(
            m.features.battery
                && m.features.bluetooth
                && m.features.rf
                && m.features.split
                && m.features.macros
        );
        assert_eq!(m.firmware[0].controller.package(), "dygma-neuron-wireless");
        let (w, h) = m.extent();
        assert!(w > 15.0 && w < 18.0 && h > 6.0 && h < 8.5, "{w} {h}");
    }

    #[test]
    fn first_install_needs_the_correct_controller_and_distinct_loader() {
        for bad in [
            DEFY.replace("focus-n2", "unknown"),
            DEFY.replace("focus-n2", "stm32-dfu"),
            DEFY.replace("0x0013", "0x0012"),
            DEFY.replace("Defy-wireless", ""),
        ] {
            assert!(Manifest::parse(&bad).is_err());
        }
    }

    #[test]
    fn published_firmware_identifies_the_model_and_each_component() {
        let manifest = Manifest::parse(DEFY).unwrap();
        let f = &manifest.firmware[0];
        assert_eq!(f.artifact(), "dygma-defy-neuron-wireless");
        assert_eq!(
            f.components().nth(1).map(|(_, name)| name).as_deref(),
            Some("dygma-defy-neuron-wireless-keyscanner")
        );
        for bad in [
            DEFY.replace("dygma-defy-neuron-wireless", "dygma-neuron-wireless"),
            DEFY.replace("dygma-defy-neuron-wireless", "dygma-raise-neuron-wireless"),
            DEFY.replace("dygma-defy-neuron-wireless", "dygma-defy-neuron-wired"),
            DEFY.replace("dygma-defy-neuron-wireless", "dygma-defy"),
            DEFY.replace("board = \"neuron-wireless\"", "board = \"neuron-wired\""),
        ] {
            assert!(Manifest::parse(&bad).is_err());
        }
    }

    #[test]
    fn factory_macros_need_space_and_a_terminator() {
        let mut m = Manifest::parse(DEFY).unwrap();
        m.macros = vec![8, 4, 0, 0];
        m.validate().unwrap();
        m.features.macros = false;
        assert!(matches!(m.validate(), Err(Error::Macros)));
        m.features.macros = true;
        m.macros.pop();
        assert!(matches!(m.validate(), Err(Error::Macros)));
        m.macros.resize(2049, 0);
        assert!(matches!(m.validate(), Err(Error::Macros)));
    }

    #[test]
    fn the_defy_layers_and_lighting_resolve() {
        let m = Manifest::parse(DEFY).unwrap();
        assert_eq!((m.leds.count, m.palette().unwrap().len()), (178, 16));
        assert_eq!(m.palette().unwrap()[2], [0, 0, 0, 255]);
        let leds: Vec<u16> = m.layout.keys.iter().filter_map(|k| k.led).collect();
        assert_eq!(leds.len(), 70);
        let led = |at: [u8; 2]| m.layout.keys.iter().find(|k| k.at == at).unwrap().led;
        assert_eq!(
            (led([0, 0]), led([0, 15]), led([4, 7]), led([4, 8])),
            (Some(0), Some(35), Some(34), Some(69))
        );
        assert_eq!(m.layers.len(), 3);
        let base = m.layer_keys(0).unwrap();
        assert_eq!(
            (base[0], base[1], base[7], base[38]),
            (0x29, 0x1e, 0, 0x4300)
        );
        assert_eq!(m.layer_keys(1).unwrap()[75], 0);
        assert_eq!(m.layer_keys(2).unwrap()[1], 0x3a);
        assert_eq!(m.multi_actions()[0], [262, 281, 2329, 283, 1]);
        assert_eq!(m.multi_actions().len(), 6);
        assert!(m.macros.is_empty());
        assert_eq!(base[79], 0);
        let glow = m.layer_colors(0).unwrap();
        assert_eq!((glow[0], glow[69], glow[70], glow[177]), (10, 6, 4, 4));
        let pad = m.layer_colors(1).unwrap();
        assert_eq!(
            (pad[0], pad[1], pad[35], pad[122], pad[123]),
            (10, 12, 5, 3, 3)
        );
        assert_eq!(pad[176..], [3, 7]);
        assert_eq!(m.layer_colors(2).unwrap()[176..], [8, 15]);
    }

    fn lit(extra: &str) -> Result<Manifest, Error> {
        let text = small(
            "{ at = [0, 0], x = 0.0, y = 0.0, led = 0 }, { at = [0, 1], x = 1.0, y = 0.0, led = 1 }",
        );
        Manifest::parse(&format!(
            "{text}[leds]\ncount = 4\npalette = [\"#102030\", \"#10203040\"]\nstrips = [{{ name = \"glow\", first = 2, count = 2 }}]\n{extra}"
        ))
    }

    #[test]
    fn preview_actions_are_named_locally_and_cannot_override_keys() {
        let base = small("{ at = [0, 0], x = 0, y = 0 }");
        let source = format!(
            r#"{base}
[preview]
Custom = {{ code = 0xf123, top = "Test", label = "Action", description = "Example" }}
[[layers]]
name = "Base"
keys = "Custom __\n__ __"
"#
        );
        assert_eq!(
            Manifest::parse(&source).unwrap().layer_keys(0).unwrap(),
            [0xf123, 0, 0, 0]
        );
        for invalid in [
            "0xef00", "0xefff", "0xf000", "0xf00c", "0xf011", "0xf019", "0xffff", "0x04",
        ] {
            assert!(matches!(
                Manifest::parse(&source.replace("0xf123", invalid)),
                Err(Error::Preview(_))
            ));
        }
        assert!(matches!(
            Manifest::parse(&source.replace("Custom", "Esc")),
            Err(Error::Preview(_))
        ));
    }

    #[test]
    fn compact_rows_follow_matrix_order_for_keys_and_colours() {
        let base =
            small("{ at = [1, 0], x = 0, y = 1, led = 1 }, { at = [0, 1], x = 1, y = 0, led = 0 }");
        let parse = |keys: &str| {
            Manifest::parse(&format!(
                r##"{base}
[leds]
palette = ["#000000", "#ffffff"]
[[layers]]
name = "test"
keys = """
{keys}
"""
[layers.colors]
keys = """
1
0
"""
"##
            ))
        };
        let mut transparent = parse("Trans").unwrap();
        assert_eq!(transparent.layer_keys(0).unwrap(), [0xffff; 4]);
        transparent
            .unassigned
            .push(Assignment::Name("Trans".into()));
        assert_eq!(transparent.layer_keys(0).unwrap(), [0; 4]);
        let m = parse("A\nB").unwrap();
        assert_eq!(m.layer_keys(0).unwrap(), [0, 4, 5, 0]);
        assert_eq!(m.layer_colors(0).unwrap(), [1, 0]);
        assert_eq!(
            parse("__ A\nB").unwrap().layer_keys(0).unwrap(),
            [0, 4, 5, 0]
        );
        for bad in ["A", "A B C\nB", "A\nB\nC"] {
            assert!(matches!(parse(bad), Err(Error::Grid { .. })));
        }
    }

    #[test]
    fn layers_and_colors_are_checked() {
        let layer = |keys: &str, colors: &str| {
            lit(&format!(
                "[[layers]]\nname = \"one\"\nkeys = \"\"\"\n{keys}\n\"\"\"\n{colors}"
            ))
        };
        let m = layer(
            "A MO(1)\n__ __",
            "[layers.colors]\nkeys = \"\"\"\n1 0\n0 0\n\"\"\"\nstrips = [1]",
        )
        .unwrap();
        assert_eq!(m.palette().unwrap(), [[16, 32, 48, 0], [16, 32, 48, 64]]);
        assert_eq!(m.layer_keys(0).unwrap(), [4, 0x442b, 0, 0]);
        assert_eq!(m.layer_colors(0).unwrap(), [1, 0, 1, 1]);
        for bad in ["0", "000", "0g", "02"] {
            let colors = format!("[layers.colors]\nstrips = [\"{bad}\"]");
            assert!(layer("Trans", &colors).is_err());
        }
        assert!(matches!(
            layer("A B", ""),
            Err(Error::Grid { what: "keys", .. })
        ));
        assert!(
            matches!(layer("A Bee\n__ __", ""), Err(Error::Cell { cell, .. }) if cell == "Bee")
        );
        assert!(matches!(
            layer("A B\nC __", ""),
            Err(Error::NoKey { at: [1, 0], .. })
        ));
        assert!(matches!(
            layer("A B\n__ __", "[layers.colors]\nkeys = 2"),
            Err(Error::Color { entry: 2, .. })
        ));
        assert!(matches!(
            layer("A B\n__ __", "[layers.colors]\nstrips = [0, 0]"),
            Err(Error::Grid {
                what: "strip colors",
                ..
            })
        ));
        assert!(matches!(
            lit("")
                .map(|_| ())
                .and(Manifest::parse(&lit_text_with_bad_strip())),
            Err(Error::Strip(_))
        ));
    }

    fn lit_text_with_bad_strip() -> String {
        format!(
            "{}[leds]\ncount = 2\nstrips = [{{ name = \"glow\", first = 1, count = 2 }}]\n",
            small("{ at = [0, 0], x = 0.0, y = 0.0 }")
        )
    }

    #[test]
    fn defaults_and_indexes() {
        let m = Manifest::parse(&small("{ at = [1, 1], x = 2.0, y = 1.0 }")).unwrap();
        let key = m.layout.keys[0].clone();
        assert_eq!((key.w, key.h, key.r), (1.0, 1.0, 0.0));
        assert_eq!(m.index(&key), 3);
        assert_eq!(m.extent(), (3.0, 2.0));
    }

    #[test]
    fn outlines_resolve_and_mirror() {
        let text = small(
            "{ at = [0, 0], x = 0.0, y = 0.0, w = 2.0, shape = \"wedge\" }, { at = [0, 1], x = 3.0, y = 0.0, w = 2.0, shape = \"wedge\", flip = true }, { at = [1, 0], x = 0.0, y = 2.0 }",
        )
        .replace(
            "[layout]",
            "[shapes]\nwedge = [[0, 0], [2, 0], [1.5, 1.5], [0, 1]]\n[layout]",
        );
        let m = Manifest::parse(&text).unwrap();
        let keys = &m.layout.keys;
        assert_eq!(m.outline(&keys[0])[2], [1.5, 1.5]);
        assert_eq!(
            m.outline(&keys[1]),
            [[2.0, 1.0], [0.5, 1.5], [0.0, 0.0], [2.0, 0.0]]
        );
        assert!(m.outline(&keys[2]).is_empty());
        assert_eq!(m.extent(), (5.0, 3.0));
    }

    #[test]
    fn rejects_invalid_manifests() {
        let bad = |keys: &str| Manifest::parse(&small(keys)).unwrap_err();
        assert!(matches!(bad(""), Error::Empty));
        assert!(matches!(
            bad("{ at = [2, 0], x = 0.0, y = 0.0 }"),
            Error::OutsideMatrix([2, 0])
        ));
        assert!(matches!(
            bad("{ at = [0, 0], x = 0.0, y = 0.0 }, { at = [0, 0], x = 1.0, y = 0.0 }"),
            Error::Duplicate([0, 0])
        ));
        assert!(matches!(
            bad("{ at = [0, 0], x = 0.0, y = 0.0, w = 0.0 }"),
            Error::Shape([0, 0])
        ));
        assert!(matches!(
            bad("{ at = [0, 0], x = 0.0, y = 0.0, color = 1 }"),
            Error::Parse(_)
        ));
        assert!(matches!(
            bad("{ at = [0, 0], x = 0.0, y = 0.0, led = 1 }"),
            Error::Led(1)
        ));
        assert!(matches!(
            bad("{ at = [0, 0], x = 0.0, y = 0.0, shape = \"wedge\" }"),
            Error::UnknownShape([0, 0])
        ));
        let thin = small("{ at = [0, 0], x = 0.0, y = 0.0 }")
            .replace("[layout]", "[shapes]\nthin = [[0, 0], [1, 1]]\n[layout]");
        assert!(matches!(Manifest::parse(&thin).unwrap_err(), Error::Outline(n) if n == "thin"));
        let other = small("{ at = [0, 0], x = 0.0, y = 0.0 }").replace("schema = 1", "schema = 2");
        assert!(matches!(
            Manifest::parse(&other).unwrap_err(),
            Error::Schema(2)
        ));
    }
}
