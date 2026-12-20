//! Key codes as the firmware stores them, decoded for labels and editing.

pub const NO_KEY: u16 = 0;
pub const TRANSPARENT: u16 = 0xffff;

pub const CTRL: u16 = 0x0100;
pub const ALT: u16 = 0x0200;
pub const ALTGR: u16 = 0x0400;
pub const SHIFT: u16 = 0x0800;
pub const GUI: u16 = 0x1000;
pub const MODIFIERS: [(u16, &str, &str); 5] = [
    (SHIFT, "Shift", "S"),
    (CTRL, "Control", "C"),
    (ALT, "Alt", "A"),
    (ALTGR, "AltGr", "G"),
    (GUI, "OS", "O"),
];

pub const LED_NEXT: u16 = 17152;
pub const LAYER_SHIFT: u16 = 17450;
pub const LAYER_LOCK: u16 = 17492;
pub const ONESHOT_MODIFIER: u16 = 49153;
pub const ONESHOT_LAYER: u16 = 49161;
pub const TAP_HOLD_MODIFIER: u16 = 49169;
pub const TAP_HOLD_LAYER: u16 = 51218;
pub const MACRO: u16 = 53852;
pub const MULTI_ACTION: u16 = 53980;
pub const AUTOSHIFT: u16 = 54115;
pub const CAPS_WORD: u16 = 54371;

pub const MACROS: u16 = 128;
pub const ONESHOT_LAYERS: u8 = 8;
pub const TAP_HOLD_LAYERS: u8 = 8;
pub const FIRST_MODIFIER: u8 = 224;

/// Hold modifiers offered for tap-hold keys, as indexes from Left Control.
pub const TAP_HOLD_MODIFIERS: [(u8, &str); 5] = [
    (0, "Control"),
    (1, "Shift"),
    (2, "Alt"),
    (3, "OS"),
    (6, "AltGr"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Transparent,
    /// A HID usage with held modifier flags.
    Key {
        usage: u8,
        mods: u16,
    },
    LayerShift(u8),
    LayerLock(u8),
    OneShotLayer(u8),
    OneShotModifier(u8),
    TapHoldModifier {
        modifier: u8,
        usage: u8,
    },
    TapHoldLayer {
        layer: u8,
        usage: u8,
    },
    Macro(u8),
    MultiAction(u8),
    AutoShift(u8),
    Special(&'static Special),
    Unknown(u16),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Special {
    pub code: u16,
    pub top: &'static str,
    pub label: &'static str,
    pub name: &'static str,
}

const fn special(code: u16, top: &'static str, label: &'static str, name: &'static str) -> Special {
    Special {
        code,
        top,
        label,
        name,
    }
}

pub const MEDIA: &[Special] = &[
    special(22733, "MEDIA", "PLAY", "Play or pause"),
    special(22711, "MEDIA", "STOP", "Stop"),
    special(22710, "MEDIA", "PREV", "Previous track"),
    special(22709, "MEDIA", "NEXT", "Next track"),
    special(22713, "MEDIA", "SHUF", "Shuffle"),
    special(19682, "MEDIA", "MUTE", "Mute"),
    special(23786, "MEDIA", "VOL-", "Volume down"),
    special(23785, "MEDIA", "VOL+", "Volume up"),
    special(0x48ea, "MEDIA", "VOL-", "Volume down (factory)"),
    special(0x48e9, "MEDIA", "VOL+", "Volume up (factory)"),
];

pub const LED: &[Special] = &[
    special(17154, "LED", "TOGGLE", "Toggle lighting"),
    special(17153, "LED", "PREV", "Previous effect"),
    special(17152, "LED", "NEXT", "Next effect"),
];

pub const SYSTEM: &[Special] = &[
    special(22712, "MEDIA", "EJECT", "Eject"),
    special(18834, "APP", "CALC", "Calculator"),
    special(18552, "APP", "CAMERA", "Camera"),
    special(23664, "SCREEN", "DIM", "Screen brightness down"),
    special(23663, "SCREEN", "BRIGHT", "Screen brightness up"),
    special(20866, "SYSTEM", "SLEEP", "Sleep"),
    special(20865, "SYSTEM", "POWER", "Shut down"),
];

pub const MOUSE_BUTTONS: &[Special] = &[
    special(20545, "MOUSE", "LEFT", "Left click"),
    special(20548, "MOUSE", "MIDDLE", "Middle click"),
    special(20546, "MOUSE", "RIGHT", "Right click"),
    special(20552, "MOUSE", "BACK", "Back"),
    special(20560, "MOUSE", "FWD", "Forward"),
];

pub const MOUSE_MOVE: &[Special] = &[
    special(20481, "MOVE", "UP", "Pointer up"),
    special(20482, "MOVE", "DOWN", "Pointer down"),
    special(20484, "MOVE", "LEFT", "Pointer left"),
    special(20488, "MOVE", "RIGHT", "Pointer right"),
];

pub const MOUSE_WHEEL: &[Special] = &[
    special(20497, "WHEEL", "UP", "Scroll up"),
    special(20498, "WHEEL", "DOWN", "Scroll down"),
    special(20500, "WHEEL", "LEFT", "Scroll left"),
    special(20504, "WHEEL", "RIGHT", "Scroll right"),
];

pub const WIRELESS: &[Special] = &[
    special(54108, "BATT", "LEVEL", "Show battery level"),
    special(54109, "BT", "PAIR", "Bluetooth pairing mode"),
    special(54111, "ENERGY", "STATUS", "Energy saving status"),
    special(54112, "RF", "STATUS", "Radio status"),
];

pub const OTHER: &[Special] = &[
    special(CAPS_WORD, "CAPS", "WORD", "Caps Word"),
    special(54113, "LENS", "TAP", "Layer Lens tap"),
    special(54114, "LENS", "HOLD", "Layer Lens hold"),
];

const GROUPS: [&[Special]; 8] = [
    MEDIA,
    LED,
    SYSTEM,
    MOUSE_BUTTONS,
    MOUSE_MOVE,
    MOUSE_WHEEL,
    WIRELESS,
    OTHER,
];

pub fn decode(code: u16) -> Action {
    let low = code as u8;
    match code {
        NO_KEY => Action::None,
        TRANSPARENT => Action::Transparent,
        1..0x2000 if usage_label(low).is_some() => Action::Key {
            usage: low,
            mods: code & 0x1f00,
        },
        LAYER_SHIFT..LAYER_LOCK if code - LAYER_SHIFT < 32 => {
            Action::LayerShift((code - LAYER_SHIFT) as u8)
        }
        LAYER_LOCK..=0x44ff => Action::LayerLock((code - LAYER_LOCK) as u8),
        ONESHOT_MODIFIER..ONESHOT_LAYER => Action::OneShotModifier((code - ONESHOT_MODIFIER) as u8),
        ONESHOT_LAYER..TAP_HOLD_MODIFIER => Action::OneShotLayer((code - ONESHOT_LAYER) as u8),
        TAP_HOLD_MODIFIER..TAP_HOLD_LAYER => {
            let offset = code - TAP_HOLD_MODIFIER;
            Action::TapHoldModifier {
                modifier: (offset >> 8) as u8,
                usage: offset as u8,
            }
        }
        TAP_HOLD_LAYER..=53265 => {
            let offset = code - TAP_HOLD_LAYER;
            Action::TapHoldLayer {
                layer: (offset >> 8) as u8,
                usage: offset as u8,
            }
        }
        MACRO..MULTI_ACTION => Action::Macro((code - MACRO) as u8),
        MULTI_ACTION..=54107 => Action::MultiAction((code - MULTI_ACTION) as u8),
        AUTOSHIFT..CAPS_WORD => Action::AutoShift((code - AUTOSHIFT) as u8),
        _ => GROUPS
            .iter()
            .flat_map(|g| g.iter())
            .find(|s| s.code == code)
            .map_or(Action::Unknown(code), Action::Special),
    }
}

pub fn key(usage: u8, mods: u16) -> u16 {
    u16::from(usage) | (mods & 0x1f00)
}

pub fn tap_hold_modifier(modifier: u8, usage: u8) -> u16 {
    TAP_HOLD_MODIFIER + (u16::from(modifier) << 8) + u16::from(usage)
}

pub fn tap_hold_layer(layer: u8, usage: u8) -> u16 {
    TAP_HOLD_LAYER + (u16::from(layer) << 8) + u16::from(usage)
}

/// The code that stores `tap` with `hold` as a tap-hold key, where the hold is a modifier or a
/// layer shift the packed form can hold.
pub fn tap_hold(tap: u16, hold: u16) -> Option<u16> {
    let usage = match decode(tap) {
        Action::Key { usage, mods: 0 } if usage < FIRST_MODIFIER => usage,
        _ => return None,
    };
    match decode(hold) {
        Action::Key { usage: m, mods: 0 } if m >= FIRST_MODIFIER => {
            Some(tap_hold_modifier(m - FIRST_MODIFIER, usage))
        }
        Action::LayerShift(n) if n < TAP_HOLD_LAYERS => Some(tap_hold_layer(n, usage)),
        _ => None,
    }
}

/// The tap key of a code that can carry a hold action.
pub fn tap_usage(code: u16) -> Option<u8> {
    match decode(code) {
        Action::Key { usage, mods: 0 } if usage < FIRST_MODIFIER => Some(usage),
        Action::TapHoldModifier { usage, .. } | Action::TapHoldLayer { usage, .. } => Some(usage),
        _ => None,
    }
}

const NAMED: &[(u8, &str, &str)] = &[
    (40, "ENTER", "Enter"),
    (41, "ESC", "Escape"),
    (42, "BKSP", "Backspace"),
    (43, "TAB", "Tab"),
    (44, "SPACE", "Space"),
    (45, "-", "Minus"),
    (46, "=", "Equals"),
    (47, "[", "Left bracket"),
    (48, "]", "Right bracket"),
    (49, "\\", "Backslash"),
    (50, "#~", "ISO hash"),
    (51, ";", "Semicolon"),
    (52, "'", "Quote"),
    (53, "`", "Backtick"),
    (54, ",", "Comma"),
    (55, ".", "Full stop"),
    (56, "/", "Slash"),
    (57, "CAPS", "Caps Lock"),
    (70, "PRINT", "Print Screen"),
    (71, "SCROLL", "Scroll Lock"),
    (72, "PAUSE", "Pause"),
    (73, "INS", "Insert"),
    (74, "HOME", "Home"),
    (75, "PGUP", "Page Up"),
    (76, "DEL", "Delete"),
    (77, "END", "End"),
    (78, "PGDN", "Page Down"),
    (79, "→", "Right arrow"),
    (80, "←", "Left arrow"),
    (81, "↓", "Down arrow"),
    (82, "↑", "Up arrow"),
    (83, "NUM", "Num Lock"),
    (84, "KP /", "Keypad divide"),
    (85, "KP *", "Keypad multiply"),
    (86, "KP -", "Keypad minus"),
    (87, "KP +", "Keypad plus"),
    (88, "KP ENT", "Keypad Enter"),
    (99, "KP .", "Keypad point"),
    (100, "<>", "ISO backslash"),
    (101, "MENU", "Menu"),
    (102, "POWER", "Power"),
    (103, "KP =", "Keypad equals"),
    (127, "MUTE", "Mute (keyboard page)"),
    (128, "VOL+", "Volume up (keyboard page)"),
    (129, "VOL-", "Volume down (keyboard page)"),
    (224, "L CTRL", "Left Control"),
    (225, "L SHIFT", "Left Shift"),
    (226, "L ALT", "Left Alt"),
    (227, "L OS", "Left OS"),
    (228, "R CTRL", "Right Control"),
    (229, "R SHIFT", "Right Shift"),
    (230, "ALTGR", "AltGr"),
    (231, "R OS", "Right OS"),
];

/// Short legend of a HID keyboard usage.
pub fn usage_label(usage: u8) -> Option<String> {
    Some(match usage {
        4..=29 => char::from(b'A' + usage - 4).to_string(),
        30..=38 => char::from(b'1' + usage - 30).to_string(),
        39 => "0".into(),
        58..=69 => format!("F{}", usage - 57),
        104..=115 => format!("F{}", usage - 91),
        89..=97 => format!("KP {}", usage - 88),
        98 => "KP 0".into(),
        _ => NAMED.iter().find(|n| n.0 == usage)?.1.into(),
    })
}

pub fn usage_name(usage: u8) -> String {
    NAMED
        .iter()
        .find(|n| n.0 == usage)
        .map(|n| n.2.to_string())
        .or_else(|| usage_label(usage))
        .unwrap_or_else(|| format!("Usage {usage}"))
}

const MODIFIER_NAMES: [&str; 8] = [
    "CTRL", "SHIFT", "ALT", "OS", "R CTRL", "R SHIFT", "ALTGR", "R OS",
];

fn modifier_name(index: u8) -> &'static str {
    MODIFIER_NAMES
        .get(usize::from(index))
        .copied()
        .unwrap_or("MOD")
}

/// Modifier flags as a short prefix such as `C+S+`.
pub fn mods_prefix(mods: u16) -> String {
    match mods & 0x1f00 {
        m if m == CTRL | ALT | SHIFT | GUI => "Hyper+".into(),
        m if m == CTRL | ALT | SHIFT => "Meh+".into(),
        m => MODIFIERS
            .iter()
            .filter(|(flag, ..)| m & flag != 0)
            .map(|(_, _, short)| format!("{short}+"))
            .collect(),
    }
}

/// The two lines drawn on a key: a small caption and the legend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Legend {
    pub top: String,
    pub label: String,
}

fn legend(top: impl Into<String>, label: impl Into<String>) -> Legend {
    Legend {
        top: top.into(),
        label: label.into(),
    }
}

pub fn describe(code: u16) -> Legend {
    let tap = |usage| usage_label(usage).unwrap_or_else(|| format!("#{usage}"));
    match decode(code) {
        Action::None => Legend::default(),
        Action::Transparent => legend("", "TRANS"),
        Action::Key { usage, mods } => legend(mods_prefix(mods), tap(usage)),
        Action::LayerShift(n) => legend("SHIFT TO", format!("L{}", u16::from(n) + 1)),
        Action::LayerLock(n) => legend("MOVE TO", format!("L{}", u16::from(n) + 1)),
        Action::OneShotLayer(n) => legend("ONESHOT", format!("L{}", u16::from(n) + 1)),
        Action::OneShotModifier(n) => legend("ONESHOT", modifier_name(n)),
        Action::TapHoldModifier { modifier, usage } => {
            legend(format!("{} /", modifier_name(modifier)), tap(usage & 0x7f))
        }
        Action::TapHoldLayer { layer, usage } => {
            legend(format!("L{} /", u16::from(layer) + 1), tap(usage & 0x7f))
        }
        Action::Macro(n) => legend("MACRO", (u16::from(n) + 1).to_string()),
        Action::MultiAction(n) => legend("MULTI", (u16::from(n) + 1).to_string()),
        Action::AutoShift(usage) => legend("AUTOSHIFT", tap(usage)),
        Action::Special(s) => legend(s.top, s.label),
        Action::Unknown(code) => legend("CODE", format!("#{code}")),
    }
}

/// A sentence for tooltips and lists.
pub fn name(code: u16) -> String {
    match decode(code) {
        Action::None => "No key".into(),
        Action::Transparent => "Transparent".into(),
        Action::Key { usage, mods } => {
            let held: Vec<&str> = MODIFIERS
                .iter()
                .filter(|(flag, ..)| mods & flag != 0)
                .map(|m| m.1)
                .collect();
            if held.is_empty() {
                usage_name(usage)
            } else {
                format!("{} + {}", held.join(" + "), usage_name(usage))
            }
        }
        Action::LayerShift(n) => format!("Shift to layer {} while held", u16::from(n) + 1),
        Action::LayerLock(n) => format!("Move to layer {}", u16::from(n) + 1),
        Action::OneShotLayer(n) => format!("One shot layer {}", u16::from(n) + 1),
        Action::OneShotModifier(n) => format!("One shot {}", usage_name(FIRST_MODIFIER + n)),
        Action::TapHoldModifier { modifier, usage } => format!(
            "{} on tap, {} on hold",
            usage_name(usage & 0x7f),
            usage_name(FIRST_MODIFIER + (modifier & 7))
        ),
        Action::TapHoldLayer { layer, usage } => format!(
            "{} on tap, layer {} on hold",
            usage_name(usage & 0x7f),
            u16::from(layer) + 1
        ),
        Action::Macro(n) => format!("Macro {}", u16::from(n) + 1),
        Action::MultiAction(n) => format!("Multi-action {}", u16::from(n) + 1),
        Action::AutoShift(usage) => format!("{} with auto shift", usage_name(usage)),
        Action::Special(s) => s.name.into(),
        Action::Unknown(code) => format!("Key code {code}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_each_range() {
        assert_eq!(decode(0), Action::None);
        assert_eq!(decode(0xffff), Action::Transparent);
        assert_eq!(decode(4), Action::Key { usage: 4, mods: 0 });
        assert_eq!(
            decode(4 + 2048 + 256),
            Action::Key {
                usage: 4,
                mods: SHIFT | CTRL
            }
        );
        assert_eq!(decode(17450), Action::LayerShift(0));
        assert_eq!(decode(17501), Action::LayerLock(9));
        assert_eq!(decode(0x4454), Action::LayerLock(0));
        assert_eq!(decode(49153), Action::OneShotModifier(0));
        assert_eq!(decode(49168), Action::OneShotLayer(7));
        assert_eq!(
            decode(49425 + 44),
            Action::TapHoldModifier {
                modifier: 1,
                usage: 44
            }
        );
        assert_eq!(
            decode(50705 + 4),
            Action::TapHoldModifier {
                modifier: 6,
                usage: 4
            }
        );
        assert_eq!(
            decode(53010 + 40),
            Action::TapHoldLayer {
                layer: 7,
                usage: 40
            }
        );
        assert_eq!(decode(53852), Action::Macro(0));
        assert_eq!(decode(53979), Action::Macro(127));
        assert_eq!(decode(53980), Action::MultiAction(0));
        assert!(matches!(decode(17152), Action::Special(s) if s.label == "NEXT"));
        assert!(matches!(decode(0x48e9), Action::Special(s) if s.label == "VOL+"));
        assert_eq!(decode(54115 + 4), Action::AutoShift(4));
        assert_eq!(decode(30000), Action::Unknown(30000));
        assert_eq!(decode(3), Action::Unknown(3));
    }

    #[test]
    fn builders_invert_decoding() {
        assert_eq!(key(4, SHIFT), 2052);
        assert_eq!(tap_hold_modifier(6, 4), 50709);
        assert_eq!(tap_hold_layer(0, 44), 51262);
        assert_eq!(tap_usage(4), Some(4));
        assert_eq!(tap_usage(tap_hold_layer(2, 40)), Some(40));
        assert_eq!(tap_usage(224), None);
        assert_eq!(tap_usage(2052), None);
    }

    #[test]
    fn legends_and_names() {
        assert_eq!(describe(0), Legend::default());
        assert_eq!(describe(4).label, "A");
        assert_eq!(describe(69).label, "F12");
        assert_eq!(describe(104).label, "F13");
        assert_eq!(describe(39).label, "0");
        assert_eq!(describe(4 + 256 + 2048), legend("S+C+", "A"));
        assert_eq!(describe(4 + 2816), legend("Meh+", "A"));
        assert_eq!(describe(17451), legend("SHIFT TO", "L2"));
        assert_eq!(describe(49425 + 44), legend("SHIFT /", "SPACE"));
        assert_eq!(describe(53853), legend("MACRO", "2"));
        assert_eq!(name(4 + 256), "Control + A");
        assert_eq!(name(49425 + 44), "Space on tap, Left Shift on hold");
        assert_eq!(name(17492), "Move to layer 1");
        assert_eq!(name(22733), "Play or pause");
    }
}
