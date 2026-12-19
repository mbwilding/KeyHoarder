#![forbid(unsafe_code)]

//! The `keyboard.toml` schema. Each keyboard under `keyboards/<vendor>/<model>/` describes its
//! identity, matrix and physical key layout once, for the firmware tooling and the Configurator.

use serde::Deserialize;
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
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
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
}

#[derive(Debug)]
pub enum Error {
    Parse(toml::de::Error),
    Schema(u32),
    Empty,
    OutsideMatrix([u8; 2]),
    Duplicate([u8; 2]),
    Shape([u8; 2]),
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

    /// Width and height of the layout in key units, including rotated corners.
    pub fn extent(&self) -> (f32, f32) {
        self.layout
            .keys
            .iter()
            .fold((0.0f32, 0.0f32), |(w, h), key| {
                let (sin, cos) = key.r.to_radians().sin_cos();
                let half_w = (key.w * cos.abs() + key.h * sin.abs()) / 2.0;
                let half_h = (key.w * sin.abs() + key.h * cos.abs()) / 2.0;
                (
                    w.max(key.x + key.w / 2.0 + half_w),
                    h.max(key.y + key.h / 2.0 + half_h),
                )
            })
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
        let key = m.layout.keys[0];
        assert_eq!((key.w, key.h, key.r), (1.0, 1.0, 0.0));
        assert_eq!(m.index(&key), 3);
        assert_eq!(m.extent(), (3.0, 2.0));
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
        let other = small("{ at = [0, 0], x = 0.0, y = 0.0 }").replace("schema = 1", "schema = 2");
        assert!(matches!(
            Manifest::parse(&other).unwrap_err(),
            Error::Schema(2)
        ));
    }
}
