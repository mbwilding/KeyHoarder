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
pub const TAP_HOLD_MODIFIER: u16 = 49169;
pub const TAP_HOLD_LAYER: u16 = 51218;
/// Layers a tap-hold key can hold.
pub const TAP_HOLD_LAYERS: u16 = 8;
pub const LAYER_RED: u16 = 0xf000;
pub const LAYER_GREEN: u16 = 0xf001;
pub const LAYER_BLUE: u16 = 0xf002;
pub const LED_DIM: u16 = 0xf003;
pub const LED_BRIGHT: u16 = 0xf004;
pub const LAYER_COLORS: u16 = 0xf005;
pub const SOLID_COLOR: u16 = 0xf006;
pub const HUE_DOWN: u16 = 0xf007;
pub const HUE_UP: u16 = 0xf008;
pub const AUDIO_TOGGLE: u16 = 0xf009;
pub const MUSIC_TOGGLE: u16 = 0xf00a;
pub const MUSIC_MODE: u16 = 0xf00b;
pub const MULTI_ACTION: u16 = 53980;
pub const BOOTLOADER: u16 = 0xf00c;
pub const BLUETOOTH_PAIRING: u16 = 0xd35d;
pub const CAPS_WORD: u16 = 54371;
const FIRST_MODIFIER: u16 = 0xe0;

const MODIFIERS: &[(&str, u16)] = &[
    ("Ctrl", 0x0100),
    ("Alt", 0x0200),
    ("AltGr", 0x0400),
    ("Shift", 0x0800),
    ("Gui", 0x1000),
];

const SHORT: &[(&str, u16)] = &[
    ("__", NONE),
    ("No", NONE),
    ("Trans", TRANSPARENT),
    ("NextEffect", NEXT_EFFECT),
    ("PreviousEffect", PREVIOUS_EFFECT),
    ("ToggleLeds", TOGGLE_LEDS),
    ("CapsWord", CAPS_WORD),
    ("Hyper", 0x1be1),
    ("Meh", 0x0be1),
    ("MouseUp", 0x5001),
    ("MouseDown", 0x5002),
    ("MouseLeft", 0x5004),
    ("MouseRight", 0x5008),
    ("WheelUp", 0x5011),
    ("WheelDown", 0x5012),
    ("WheelLeft", 0x5014),
    ("WheelRight", 0x5018),
    ("MiddleClick", 0x5044),
    ("LeftClick", 0x5041),
    ("RightClick", 0x5042),
    ("BrowserBack", 0x4a24),
    ("LayerRed", LAYER_RED),
    ("LayerGreen", LAYER_GREEN),
    ("LayerBlue", LAYER_BLUE),
    ("LedDim", LED_DIM),
    ("LedBright", LED_BRIGHT),
    ("LayerColors", LAYER_COLORS),
    ("SolidColor", SOLID_COLOR),
    ("HueDown", HUE_DOWN),
    ("HueUp", HUE_UP),
    ("AudioToggle", AUDIO_TOGGLE),
    ("MusicToggle", MUSIC_TOGGLE),
    ("MusicMode", MUSIC_MODE),
    ("Bootloader", BOOTLOADER),
    ("MediaPlay", 22733),
    ("MediaShuffle", 22713),
    ("MediaEject", 22712),
    ("ScreenDim", 23664),
    ("ScreenBright", 23663),
    ("Camera", 18552),
    ("Calculator", 18834),
    ("SystemSleep", 20866),
    ("SystemPower", 20865),
    ("MediaStop", 22711),
    ("MediaPrevious", 22710),
    ("MediaNext", 22709),
    ("MediaMute", 19682),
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

fn plain(name: &str) -> Option<u16> {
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

fn usage(name: &str) -> Option<u16> {
    plain(name).filter(|code| (1..FIRST_MODIFIER).contains(code))
}

/// The key code a layer cell names: a [`Key`] variant such as `Esc`, a digit, `__` for no
/// key, `Trans`, a lighting or media key, `CapsWord`, `MoveTo(n)`, `Toggle(n)` or
/// `Momentary(n)` with a layer counted from one, or a raw code such as `0x4300`. `Shift+1`
/// holds modifiers with a key, and `Enter/LShift` or `Space/Momentary(2)` is a key when
/// tapped and a modifier or layer when held.
pub fn code(name: &str) -> Option<u16> {
    if let Some((tap, hold)) = name.split_once('/') {
        let tap = usage(tap)?;
        let hold = plain(hold)?;
        return if (FIRST_MODIFIER..FIRST_MODIFIER + 8).contains(&hold) {
            Some(TAP_HOLD_MODIFIER + ((hold - FIRST_MODIFIER) << 8) + tap)
        } else if (MOMENTARY_LAYER..MOMENTARY_LAYER + TAP_HOLD_LAYERS).contains(&hold) {
            Some(TAP_HOLD_LAYER + ((hold - MOMENTARY_LAYER) << 8) + tap)
        } else {
            None
        };
    }
    if let Some((held, key)) = name.rsplit_once('+') {
        let mut code = usage(key)?;
        for part in held.split('+') {
            code |= MODIFIERS.iter().find(|(n, _)| *n == part)?.1;
        }
        return Some(code);
    }
    plain(name)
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

    #[test]
    fn cells_name_modified_and_tap_hold_keys() {
        assert_eq!(code("Shift+1"), Some(0x081e));
        assert_eq!(code("Ctrl+Shift+Tab"), Some(0x092b));
        assert_eq!(code("Hyper+Tab"), None);
        assert_eq!(code("Shift+LShift"), None);
        assert_eq!(code("Backspace/LShift"), Some(49169 + 0x100 + 0x2a));
        assert_eq!(code("Slash/RAlt"), Some(49169 + 0x600 + 0x38));
        assert_eq!(code("Enter/Momentary(2)"), Some(51218 + 0x100 + 0x28));
        assert_eq!(code("Enter/Momentary(9)"), None);
        assert_eq!(code("LShift/LCtrl"), None);
        assert_eq!(code("Enter/A"), None);
        assert_eq!(code("CapsWord"), Some(54371));
    }
}
