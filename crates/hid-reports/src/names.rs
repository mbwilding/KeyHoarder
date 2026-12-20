//! The names a `keyboard.toml` layer uses for key codes.

use crate::Key;

pub const NONE: u16 = 0;
pub const TRANSPARENT: u16 = 0xffff;
pub const NEXT_EFFECT: u16 = 0x4300;
pub const PREVIOUS_EFFECT: u16 = 0x4301;
pub const TOGGLE_LEDS: u16 = 0x4302;
pub const TOGGLE_LAYER: u16 = 0x4400;
pub const MOMENTARY_LAYER: u16 = TOGGLE_LAYER + 42;
pub const MOVE_TO_LAYER: u16 = MOMENTARY_LAYER + 42;
/// Layers a layer key can name.
pub const LAYERS: u16 = 32;

const SHORT: &[(&str, u16)] = &[
    ("__", NONE),
    ("No", NONE),
    ("Trans", TRANSPARENT),
    ("NextEffect", NEXT_EFFECT),
    ("PreviousEffect", PREVIOUS_EFFECT),
    ("ToggleLeds", TOGGLE_LEDS),
    ("1", Key::N1 as u16),
    ("2", Key::N2 as u16),
    ("3", Key::N3 as u16),
    ("4", Key::N4 as u16),
    ("5", Key::N5 as u16),
    ("6", Key::N6 as u16),
    ("7", Key::N7 as u16),
    ("8", Key::N8 as u16),
    ("9", Key::N9 as u16),
    ("0", Key::N0 as u16),
];

const LAYER_KEYS: &[(&str, u16)] = &[
    ("MoveTo", MOVE_TO_LAYER),
    ("Toggle", TOGGLE_LAYER),
    ("Momentary", MOMENTARY_LAYER),
];

fn number(text: &str) -> Option<u16> {
    match text.strip_prefix("0x") {
        Some(hex) => u16::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// The key code a layer cell names: a [`Key`] variant such as `Esc`, a digit, `__` for no
/// key, `Trans`, a lighting key, `MoveTo(n)`, `Toggle(n)` or `Momentary(n)` with a layer
/// counted from one, or a raw code such as `0x4300`.
pub fn code(name: &str) -> Option<u16> {
    if let Some(&(_, code)) = SHORT.iter().find(|(n, _)| *n == name) {
        return Some(code);
    }
    if let Some(&(_, key)) = Key::ALL.iter().find(|(n, _)| *n == name) {
        return Some(key as u16);
    }
    for &(prefix, base) in LAYER_KEYS {
        if let Some(layer) = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix('('))
            .and_then(|rest| rest.strip_suffix(')'))
        {
            let layer = layer.parse::<u16>().ok()?;
            return (1..=LAYERS).contains(&layer).then(|| base + layer - 1);
        }
    }
    name.starts_with("0x").then(|| number(name)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_name_keys_layers_and_raw_codes() {
        assert_eq!(code("Esc"), Some(0x29));
        assert_eq!(code("1"), Some(0x1e));
        assert_eq!(code("__"), Some(0));
        assert_eq!(code("Trans"), Some(0xffff));
        assert_eq!(code("NextEffect"), Some(0x4300));
        assert_eq!(code("MoveTo(1)"), Some(0x4454));
        assert_eq!(code("Momentary(2)"), Some(0x442b));
        assert_eq!(code("Toggle(10)"), Some(0x4409));
        assert_eq!(code("0x4302"), Some(0x4302));
        assert_eq!(code("MoveTo(0)"), None);
        assert_eq!(code("MoveTo(33)"), None);
        assert_eq!(code("Escape"), None);
        assert_eq!(code("12"), None);
    }
}
