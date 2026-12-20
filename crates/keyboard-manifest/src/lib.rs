#![forbid(unsafe_code)]

//! The `keyboard.toml` schema. Each keyboard under `keyboards/<vendor>/<model>/` describes its
//! identity, matrix and physical key layout once, for the firmware tooling and the Configurator.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub keyboard: Identity,
    pub usb: Usb,
    pub matrix: Matrix,
    /// What the Configurator offers for this keyboard.
    #[serde(default)]
    pub features: Features,
    /// Firmware binaries built for this keyboard, one per controller.
    #[serde(default)]
    pub firmware: Vec<Firmware>,
    /// Named keycap outlines for keys that are not rectangles. Points are in key units from the
    /// top left of the key's own box, before its rotation.
    #[serde(default)]
    pub shapes: BTreeMap<String, Vec<[f32; 2]>>,
    pub layout: Layout,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Features {
    pub macros: bool,
    pub superkeys: bool,
    pub combos: bool,
    pub mouse_keys: bool,
    pub lighting: bool,
    /// Battery, radio and Bluetooth settings.
    pub wireless: bool,
    /// Two halves with their own connection state.
    pub split: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firmware {
    /// The board name the firmware reports.
    pub board: String,
    /// Cargo package of the firmware crate, in `keyboards/<vendor>/<model>/<board>/`.
    pub package: String,
    pub target: String,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// Directory names under `keyboards/`, as the firmware reports them.
    pub vendor: String,
    pub model: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usb {
    pub vendor_id: u16,
    pub product_id: u16,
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
}

#[derive(Debug)]
pub enum Error {
    Parse(toml::de::Error),
    Schema(u32),
    Empty,
    OutsideMatrix([u8; 2]),
    Duplicate([u8; 2]),
    Shape([u8; 2]),
    UnknownShape([u8; 2]),
    Outline(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "{e}"),
            Self::Schema(v) => write!(f, "schema {v} is not supported, expected {SCHEMA}"),
            Self::Empty => f.write_str("the matrix or the layout is empty"),
            Self::OutsideMatrix(at) => write!(f, "key {at:?} is outside the matrix"),
            Self::Duplicate(at) => write!(f, "key {at:?} appears twice"),
            Self::Shape(at) => write!(f, "key {at:?} has an invalid position or size"),
            Self::UnknownShape(at) => write!(f, "key {at:?} names a shape that is not defined"),
            Self::Outline(name) => write!(f, "shape {name:?} needs three or more finite points"),
        }
    }
}

impl std::error::Error for Error {}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, Error> {
        let manifest: Self = toml::from_str(text).map_err(Error::Parse)?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<(), Error> {
        if self.schema != SCHEMA {
            return Err(Error::Schema(self.schema));
        }
        if self.matrix.rows == 0 || self.matrix.columns == 0 || self.layout.keys.is_empty() {
            return Err(Error::Empty);
        }
        for (name, points) in &self.shapes {
            if points.len() < 3 || points.iter().flatten().any(|v| !v.is_finite()) {
                return Err(Error::Outline(name.clone()));
            }
        }
        let mut seen = vec![false; self.positions()];
        for key in &self.layout.keys {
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
        Ok(())
    }

    /// Matrix positions per layer.
    pub fn positions(&self) -> usize {
        usize::from(self.matrix.rows) * usize::from(self.matrix.columns)
    }

    /// The key's index into a layer of the keymap.
    pub fn index(&self, key: &Key) -> usize {
        usize::from(key.at[0]) * usize::from(self.matrix.columns) + usize::from(key.at[1])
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

    /// Width and height of the layout in key units, including rotated corners.
    pub fn extent(&self) -> (f32, f32) {
        let mut extent = (0.0f32, 0.0f32);
        for key in &self.layout.keys {
            let mut corners = self.outline(key);
            if corners.is_empty() {
                corners = vec![[0.0, 0.0], [key.w, 0.0], [key.w, key.h], [0.0, key.h]];
            }
            let (sin, cos) = key.r.to_radians().sin_cos();
            let centre = [key.w / 2.0, key.h / 2.0];
            for [x, y] in corners {
                let (dx, dy) = (x - centre[0], y - centre[1]);
                extent.0 = extent.0.max(key.x + centre[0] + dx * cos - dy * sin);
                extent.1 = extent.1.max(key.y + centre[1] + dx * sin + dy * cos);
            }
        }
        extent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFY: &str = include_str!("../../../keyboards/dygma/defy/keyboard.toml");

    fn small(keys: &str) -> String {
        format!(
            "schema = 1\n[keyboard]\nvendor = \"v\"\nmodel = \"m\"\nname = \"n\"\n[usb]\nvendor_id = 1\nproduct_id = 2\n[matrix]\nrows = 2\ncolumns = 2\n[layout]\nkeys = [{keys}]\n"
        )
    }

    #[test]
    fn the_defy_manifest_is_valid() {
        let m = Manifest::parse(DEFY).unwrap();
        assert_eq!(
            (m.keyboard.vendor.as_str(), m.keyboard.model.as_str()),
            ("dygma", "defy")
        );
        assert_eq!((m.usb.vendor_id, m.usb.product_id), (0x35ef, 0x0012));
        assert_eq!(m.positions(), 80);
        assert_eq!(m.layout.keys.len(), 70);
        let thumbs = m.layout.keys.iter().filter(|k| k.at[0] == 4).count();
        assert_eq!(thumbs, 16);
        assert!(m.features.wireless && m.features.split && m.features.macros);
        assert_eq!(m.firmware[0].package, "dygma-neuron-wireless");
        let (w, h) = m.extent();
        assert!(w > 15.0 && w < 18.0 && h > 6.0 && h < 8.5, "{w} {h}");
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
            bad("{ at = [0, 0], x = 0.0, y = 0.0, led = 1 }"),
            Error::Parse(_)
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
