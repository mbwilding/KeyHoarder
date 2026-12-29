//! Key codes as the firmware stores them, decoded for labels and editing.

use crate::platform;
use hid_reports::names as keys;

pub const NO_KEY: u16 = 0;
pub const TRANSPARENT: u16 = 0xffff;

pub const CTRL: u16 = 0x0100;
pub const ALT: u16 = 0x0200;
pub const RIGHT_ALT: u16 = 0x0400;
pub const RIGHT_ALT_LABEL: &str = "R Alt";
pub const SHIFT: u16 = 0x0800;
pub const GUI: u16 = 0x1000;

pub fn modifiers() -> [(u16, &'static str, &'static str); 5] {
    let key = platform::current().super_key();
    [
        (SHIFT, "Shift", "S"),
        (CTRL, "Control", "C"),
        (ALT, "Alt", "A"),
        (RIGHT_ALT, "Right Alt", RIGHT_ALT_LABEL),
        (GUI, key.name, key.short),
    ]
}

pub const LED_NEXT: u16 = 17152;
pub const LAYER_TOGGLE: u16 = 0x4400;
pub const LAYER_SHIFT: u16 = 17450;
pub const LAYER_LOCK: u16 = 17492;
pub const ONESHOT_MODIFIER: u16 = 49153;
pub const ONESHOT_LAYER: u16 = hid_reports::names::ONESHOT_LAYER;
pub const TAP_HOLD_MODIFIER: u16 = 49169;
pub const TAP_HOLD_LAYER: u16 = 51218;
pub const MACRO: u16 = 53852;
pub const MULTI_ACTION: u16 = 53980;
pub const AUTOSHIFT: u16 = 54115;
pub const CAPS_WORD: u16 = 54371;

pub const MACROS: u16 = 128;
pub const ONESHOT_LAYERS: u8 = hid_reports::names::ONESHOT_LAYERS as u8;
pub const TAP_HOLD_LAYERS: u8 = 8;
pub const FIRST_MODIFIER: u8 = 224;

/// Hold modifiers offered for tap-hold keys, as indexes from Left Control.
pub fn tap_hold_modifiers() -> [(u8, &'static str); 5] {
    [
        (0, "Control"),
        (1, "Shift"),
        (2, "Alt"),
        (3, platform::current().super_key().name),
        (6, RIGHT_ALT_LABEL),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Transparent,
    /// A HID usage with held modifier flags.
    Key {
        usage: u8,
        mods: u16,
    },
    LayerToggle(u8),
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

pub use keyboards::Special;

const fn special(code: u16, top: &'static str, label: &'static str, name: &'static str) -> Special {
    Special {
        code,
        top,
        label,
        name,
    }
}

pub const MEDIA: &[Special] = &[
    special(22733, "Media", "Play", "Play or pause"),
    special(22711, "Media", "Stop", "Stop"),
    special(22710, "Media", "Prev", "Previous track"),
    special(22709, "Media", "Next", "Next track"),
    special(22713, "Media", "Shuf", "Shuffle"),
    special(19682, "Media", "Mute", "Mute"),
    special(
        hid_reports::names::MEDIA_VOLUME_DOWN,
        "Media",
        "Vol-",
        "Volume down",
    ),
    special(
        hid_reports::names::MEDIA_VOLUME_UP,
        "Media",
        "Vol+",
        "Volume up",
    ),
];

pub const LED: &[Special] = &[
    special(17154, "LED", "Toggle", "Toggle lighting"),
    special(17153, "LED", "Prev", "Previous effect"),
    special(17152, "LED", "Next", "Next effect"),
    special(keys::LAYER_COLORS, "LED", "Layers", "Layer colors"),
    special(keys::LED_DIM, "LED", "Dim", "Dim LEDs"),
    special(keys::LED_BRIGHT, "LED", "Bright", "Brighten LEDs"),
    special(keys::SOLID_COLOR, "LED", "Solid", "Solid color"),
    special(keys::HUE_DOWN, "LED", "Hue−", "Hue down"),
    special(keys::HUE_UP, "LED", "Hue+", "Hue up"),
    special(keys::LAYER_RED, "LED", "Red", "Red preset"),
    special(keys::LAYER_GREEN, "LED", "Green", "Green preset"),
    special(keys::LAYER_BLUE, "LED", "Blue", "Blue preset"),
];

pub const AUDIO: &[Special] = &[
    special(keys::AUDIO_TOGGLE, "Audio", "Toggle", "Toggle audio"),
    special(keys::MUSIC_TOGGLE, "Music", "Toggle", "Toggle music"),
    special(keys::MUSIC_MODE, "Music", "Mode", "Music mode"),
];

pub const SYSTEM: &[Special] = &[
    special(
        hid_reports::names::BOOTLOADER,
        "",
        "Flash",
        "Flash (enter bootloader)",
    ),
    special(keys::OVERLAY, "", "Overlay", "Overlay"),
    special(0x4a24, "Browser", "Back", "Browser back"),
    special(22712, "Media", "Eject", "Eject"),
    special(18834, "App", "Calc", "Calculator"),
    special(18552, "App", "Camera", "Camera"),
    special(23664, "Screen", "Dim", "Screen brightness down"),
    special(23663, "Screen", "Bright", "Screen brightness up"),
    special(20866, "System", "Sleep", "Sleep"),
    special(20865, "System", "Power", "Shut down"),
];

pub const MOUSE_BUTTONS: &[Special] = &[
    special(20545, "Click", "Left", "Left click"),
    special(20548, "Click", "Middle", "Middle click"),
    special(20546, "Click", "Right", "Right click"),
    special(20552, "Mouse", "Back", "Mouse back"),
    special(20560, "Mouse", "Fwd", "Mouse forward"),
];

pub const MOUSE_MOVE: &[Special] = &[
    special(20481, "Mouse", "Up", "Mouse up"),
    special(20482, "Mouse", "Down", "Mouse down"),
    special(20484, "Mouse", "Left", "Mouse left"),
    special(20488, "Mouse", "Right", "Mouse right"),
];

pub const MOUSE_WHEEL: &[Special] = &[
    special(20497, "Scroll", "Up", "Scroll up"),
    special(20498, "Scroll", "Down", "Scroll down"),
    special(20500, "Scroll", "Left", "Scroll left"),
    special(20504, "Scroll", "Right", "Scroll right"),
];

pub const BATTERY: &[Special] = &[special(
    hid_reports::names::BATTERY_LEVEL,
    "Batt",
    "Level",
    "Battery shortcut inactive.",
)];

pub const WIRELESS: &[Special] = &[
    special(hid_reports::names::BLUETOOTH_KEYS[0], "", "BT1", "BT1"),
    special(hid_reports::names::BLUETOOTH_KEYS[1], "", "BT2", "BT2"),
    special(hid_reports::names::BLUETOOTH_KEYS[2], "", "BT3", "BT3"),
    special(hid_reports::names::BLUETOOTH_KEYS[3], "", "BT4", "BT4"),
    special(hid_reports::names::BLUETOOTH_KEYS[4], "", "BT5", "BT5"),
    special(
        hid_reports::names::BLUETOOTH_KEYS[5],
        "Clear",
        "BT1",
        "Clear BT1",
    ),
    special(
        hid_reports::names::BLUETOOTH_KEYS[6],
        "Clear",
        "BT2",
        "Clear BT2",
    ),
    special(
        hid_reports::names::BLUETOOTH_KEYS[7],
        "Clear",
        "BT3",
        "Clear BT3",
    ),
    special(
        hid_reports::names::BLUETOOTH_KEYS[8],
        "Clear",
        "BT4",
        "Clear BT4",
    ),
    special(
        hid_reports::names::BLUETOOTH_KEYS[9],
        "Clear",
        "BT5",
        "Clear BT5",
    ),
];

pub const OTHER: &[Special] = &[special(CAPS_WORD, "Caps", "Word", "Caps Word")];

const GROUPS: [&[Special]; 11] = [
    AUDIO,
    keyboards::PREVIEW,
    MEDIA,
    LED,
    SYSTEM,
    MOUSE_BUTTONS,
    MOUSE_MOVE,
    MOUSE_WHEEL,
    BATTERY,
    WIRELESS,
    OTHER,
];

pub fn special_name(s: &Special) -> &'static str {
    match s.name {
        "Play or pause" => tr!("special.play_or_pause"),
        "Stop" => tr!("special.stop"),
        "Previous track" => tr!("special.previous_track"),
        "Next track" => tr!("special.next_track"),
        "Shuffle" => tr!("special.shuffle"),
        "Mute" => tr!("special.mute"),
        "Volume down" => tr!("special.volume_down"),
        "Volume up" => tr!("special.volume_up"),
        "Toggle lighting" => tr!("special.toggle_lighting"),
        "Previous effect" => tr!("special.previous_effect"),
        "Next effect" => tr!("special.next_effect"),
        "Layer colors" => tr!("special.layer_colors"),
        "Dim LEDs" => tr!("special.dim_leds"),
        "Brighten LEDs" => tr!("special.brighten_leds"),
        "Solid color" => tr!("special.solid_color"),
        "Hue down" => tr!("special.hue_down"),
        "Hue up" => tr!("special.hue_up"),
        "Red preset" => tr!("special.red_preset"),
        "Green preset" => tr!("special.green_preset"),
        "Blue preset" => tr!("special.blue_preset"),
        "Toggle audio" => tr!("special.toggle_audio"),
        "Toggle music" => tr!("special.toggle_music"),
        "Music mode" => tr!("special.music_mode"),
        "Flash (enter bootloader)" => tr!("special.flash_enter_bootloader"),
        "Overlay" => tr!("special.overlay"),
        "Browser back" => tr!("special.browser_back"),
        "Eject" => tr!("special.eject"),
        "Calculator" => tr!("special.calculator"),
        "Camera" => tr!("special.camera"),
        "Screen brightness down" => tr!("special.screen_brightness_down"),
        "Screen brightness up" => tr!("special.screen_brightness_up"),
        "Sleep" => tr!("special.sleep"),
        "Shut down" => tr!("special.shut_down"),
        "Left click" => tr!("special.left_click"),
        "Middle click" => tr!("special.middle_click"),
        "Right click" => tr!("special.right_click"),
        "Mouse back" => tr!("special.mouse_back"),
        "Mouse forward" => tr!("special.mouse_forward"),
        "Mouse up" => tr!("special.mouse_up"),
        "Mouse down" => tr!("special.mouse_down"),
        "Mouse left" => tr!("special.mouse_left"),
        "Mouse right" => tr!("special.mouse_right"),
        "Scroll up" => tr!("special.scroll_up"),
        "Scroll down" => tr!("special.scroll_down"),
        "Scroll left" => tr!("special.scroll_left"),
        "Scroll right" => tr!("special.scroll_right"),
        "Battery shortcut inactive." => {
            tr!("special.battery_shortcut_inactive")
        }
        "Bluetooth" => tr!("special.bluetooth"),
        "Caps Word" => tr!("special.caps_word"),
        name => name,
    }
}

pub fn same_action(a: u16, b: u16) -> bool {
    a == b || (hid_reports::is_consumer(a) && hid_reports::is_consumer(b) && (a ^ b) & 0x03ff == 0)
}

pub fn decode(code: u16) -> Action {
    let low = code as u8;
    match code {
        NO_KEY => Action::None,
        TRANSPARENT => Action::Transparent,
        1..0x2000 if usage_label(low).is_some() => Action::Key {
            usage: low,
            mods: code & 0x1f00,
        },
        LAYER_TOGGLE..LAYER_SHIFT if code - LAYER_TOGGLE < 32 => {
            Action::LayerToggle((code - LAYER_TOGGLE) as u8)
        }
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
            .find(|s| same_action(s.code, code))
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

const NAMED: &[(u8, &str, rune_i18n::Key)] = &[
    (40, "Enter", crate::i18n::key("usage.enter")),
    (41, "Esc", crate::i18n::key("usage.escape")),
    (42, "Backspace", crate::i18n::key("usage.backspace")),
    (43, "Tab", crate::i18n::key("usage.tab")),
    (44, "Space", crate::i18n::key("usage.space")),
    (45, "-", crate::i18n::key("usage.minus")),
    (46, "=", crate::i18n::key("usage.equals")),
    (47, "[", crate::i18n::key("usage.left_bracket")),
    (48, "]", crate::i18n::key("usage.right_bracket")),
    (49, "\\", crate::i18n::key("usage.backslash")),
    (50, "#~", crate::i18n::key("usage.iso_hash")),
    (51, ";", crate::i18n::key("usage.semicolon")),
    (52, "'", crate::i18n::key("usage.quote")),
    (53, "`", crate::i18n::key("usage.backtick")),
    (54, ",", crate::i18n::key("usage.comma")),
    (55, ".", crate::i18n::key("usage.period")),
    (56, "/", crate::i18n::key("usage.slash")),
    (57, "Caps", crate::i18n::key("usage.caps_lock")),
    (70, "Print", crate::i18n::key("usage.print_screen")),
    (71, "Scroll", crate::i18n::key("usage.scroll_lock")),
    (72, "Pause", crate::i18n::key("usage.pause")),
    (73, "Ins", crate::i18n::key("usage.insert")),
    (74, "Home", crate::i18n::key("usage.home")),
    (75, "PgUp", crate::i18n::key("usage.page_up")),
    (76, "Del", crate::i18n::key("usage.delete")),
    (77, "End", crate::i18n::key("usage.end")),
    (78, "PgDn", crate::i18n::key("usage.page_down")),
    (79, "→", crate::i18n::key("usage.right_arrow")),
    (80, "←", crate::i18n::key("usage.left_arrow")),
    (81, "↓", crate::i18n::key("usage.down_arrow")),
    (82, "↑", crate::i18n::key("usage.up_arrow")),
    (83, "Num", crate::i18n::key("usage.num_lock")),
    (84, "KP /", crate::i18n::key("usage.keypad_divide")),
    (85, "KP *", crate::i18n::key("usage.keypad_multiply")),
    (86, "KP -", crate::i18n::key("usage.keypad_minus")),
    (87, "KP +", crate::i18n::key("usage.keypad_plus")),
    (88, "KP Ent", crate::i18n::key("usage.keypad_enter")),
    (99, "KP .", crate::i18n::key("usage.keypad_point")),
    (100, "<>", crate::i18n::key("usage.iso_backslash")),
    (101, "Menu", crate::i18n::key("usage.menu")),
    (102, "Power", crate::i18n::key("usage.power")),
    (103, "KP =", crate::i18n::key("usage.keypad_equals")),
    (127, "Mute", crate::i18n::key("usage.mute_keyboard_page")),
    (
        128,
        "Vol+",
        crate::i18n::key("usage.volume_up_keyboard_page"),
    ),
    (
        129,
        "Vol-",
        crate::i18n::key("usage.volume_down_keyboard_page"),
    ),
    (224, "L Ctrl", crate::i18n::key("usage.left_control")),
    (225, "L Shift", crate::i18n::key("usage.left_shift")),
    (226, "L Alt", crate::i18n::key("usage.left_alt")),
    (228, "R Ctrl", crate::i18n::key("usage.right_control")),
    (229, "R Shift", crate::i18n::key("usage.right_shift")),
    (230, RIGHT_ALT_LABEL, crate::i18n::key("usage.right_alt")),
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
        227 | 231 => {
            let side = if usage == 227 { "L" } else { "R" };
            format!("{side} {}", platform::current().super_key().short)
        }
        _ => NAMED.iter().find(|n| n.0 == usage)?.1.into(),
    })
}

pub fn usage_name(usage: u8) -> String {
    if matches!(usage, 227 | 231) {
        let side = if usage == 227 {
            tr!("nav.left")
        } else {
            tr!("nav.right")
        };
        return format!("{side} {}", platform::current().super_key().name);
    }
    NAMED
        .iter()
        .find(|n| n.0 == usage)
        .map(|n| crate::i18n::LANGUAGE.text(n.2).to_string())
        .or_else(|| usage_label(usage))
        .unwrap_or_else(|| tr!("keycode.usage_usage", usage = usage))
}

fn modifier_name(index: u8) -> String {
    let Some(label) = usage_label(FIRST_MODIFIER + index) else {
        return "Mod".into();
    };
    label.trim_start_matches("L ").into()
}

fn chord_name(mods: u16) -> Option<&'static str> {
    const MEH: u16 = CTRL | ALT | SHIFT;
    const HYPER: u16 = MEH | GUI;
    match mods {
        HYPER => Some("Hyper"),
        MEH => Some("Meh"),
        _ => None,
    }
}

pub fn modified_label(usage: u8, mods: u16) -> Option<&'static str> {
    if mods == SHIFT {
        return super::text::symbols(usage).map(|(_, shifted)| shifted);
    }
    let base = match usage {
        224 => CTRL,
        225 => SHIFT,
        226 => ALT,
        227 => GUI,
        _ => return None,
    };
    chord_name(mods | base)
}

/// Modifier flags as a short prefix such as `C+S+`.
pub fn mods_prefix(mods: u16) -> String {
    let mods = mods & 0x1f00;
    if mods == 0 {
        return String::new();
    }
    if let Some(chord) = chord_name(mods) {
        return format!("{chord}+");
    }
    modifiers()
        .iter()
        .filter(|(flag, ..)| mods & flag != 0)
        .map(|(_, _, short)| format!("{short}+"))
        .collect()
}

/// The two lines drawn on a key: a small caption and the legend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Legend {
    pub top: String,
    pub label: String,
}

impl Legend {
    pub fn caption(&self) -> &str {
        self.top.strip_suffix(" /").unwrap_or(&self.top)
    }

    fn on_key(self) -> String {
        if matches!(self.top.as_str(), "Mouse" | "Scroll") {
            let arrow = match self.label.as_str() {
                "Up" => "↑",
                "Down" => "↓",
                "Left" => "←",
                "Right" => "→",
                _ => return format!("{} {}", self.top, self.label),
            };
            return format!("{} {arrow}", self.top);
        }
        if self.top.is_empty() {
            self.label
        } else {
            self.compact()
        }
    }

    pub fn compact(self) -> String {
        let label = if self.top.is_empty() {
            self.label
        } else if let Some(hold) = self.top.strip_suffix(" /") {
            format!("{hold}/{}", self.label)
        } else if self.top.ends_with('+') {
            format!("{}{}", self.top, self.label)
        } else {
            format!("{} {}", self.top, self.label)
        };
        if label.is_ascii() {
            return label;
        }
        label
            .replace('←', "Left")
            .replace('→', "Right")
            .replace('↑', "Up")
            .replace('↓', "Down")
    }
}

fn legend(top: impl Into<String>, label: impl Into<String>) -> Legend {
    Legend {
        top: top.into(),
        label: label.into(),
    }
}

pub fn describe_actions([tap, hold, a, b, c]: [u16; 5]) -> Legend {
    let tap = describe(tap);
    if [a, b, c] != [NO_KEY; 3] {
        return legend("Multi", tap.on_key());
    }
    if hold == NO_KEY {
        return tap;
    }
    let caption = match decode(hold) {
        Action::Key { usage, mods: 0 } if usage >= FIRST_MODIFIER => {
            modifier_name(usage - FIRST_MODIFIER)
        }
        Action::LayerShift(_) => describe(hold).label,
        _ => describe(hold).on_key(),
    };
    legend(format!("{caption} /"), tap.on_key())
}

pub fn describe(code: u16) -> Legend {
    let tap = |usage| usage_label(usage).unwrap_or_else(|| format!("#{usage}"));
    match decode(code) {
        Action::None => Legend::default(),
        Action::Transparent => legend("", "Trans"),
        Action::Key { usage, mods } => match modified_label(usage, mods) {
            Some(label) => legend("", label),
            None => legend(mods_prefix(mods), tap(usage)),
        },
        Action::LayerToggle(n) => legend("Toggle", format!("L{}", u16::from(n) + 1)),
        Action::LayerShift(n) => legend("Shift To", format!("L{}", u16::from(n) + 1)),
        Action::LayerLock(n) => legend("Move To", format!("L{}", u16::from(n) + 1)),
        Action::OneShotLayer(n) => legend("One Shot", format!("L{}", u16::from(n) + 1)),
        Action::OneShotModifier(n) => legend("One Shot", modifier_name(n)),
        Action::TapHoldModifier { modifier, usage } => {
            legend(format!("{} /", modifier_name(modifier)), tap(usage & 0x7f))
        }
        Action::TapHoldLayer { layer, usage } => {
            legend(format!("L{} /", u16::from(layer) + 1), tap(usage & 0x7f))
        }
        Action::Macro(n) => legend("Macro", (u16::from(n) + 1).to_string()),
        Action::MultiAction(n) => legend("Multi", (u16::from(n) + 1).to_string()),
        Action::AutoShift(usage) => legend("Auto Shift", tap(usage)),
        Action::Special(s) => legend(s.top, s.label),
        Action::Unknown(code) => legend("Code", format!("#{code}")),
    }
}

/// The wording for action cards and chord results.
pub fn action_label(code: u16) -> String {
    match decode(code) {
        Action::Key { usage, mods } if usage >= FIRST_MODIFIER || mods & RIGHT_ALT != 0 => {
            describe(code).compact()
        }
        Action::OneShotModifier(_) | Action::TapHoldModifier { .. } => describe(code).compact(),
        Action::Special(s) if s.code == BATTERY[0].code => tr!("keycode.battery_inactive").into(),
        _ => name(code),
    }
}

/// A sentence for tooltips and lists.
pub fn name(code: u16) -> String {
    match decode(code) {
        Action::None => tr!("keycode.no_key").into(),
        Action::Transparent => tr!("keycode.transparent").into(),
        Action::Key { usage, mods } => {
            if let Some(label) = modified_label(usage, mods) {
                return label.into();
            }
            let held: Vec<&str> = modifiers()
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
        Action::LayerToggle(n) => tr!("keycode.toggle_layer_number", number = u16::from(n) + 1),
        Action::LayerShift(n) => tr!(
            "keycode.shift_to_layer_number_while_held",
            number = u16::from(n) + 1
        ),
        Action::LayerLock(n) => tr!("keycode.move_to_layer_number", number = u16::from(n) + 1),
        Action::OneShotLayer(n) => tr!("keycode.one_shot_layer_number", number = u16::from(n) + 1),
        Action::OneShotModifier(n) => tr!(
            "keycode.one_shot_modifier",
            modifier = usage_name(FIRST_MODIFIER + n)
        ),
        Action::TapHoldModifier { modifier, usage } => tr!(
            "keycode.key_on_tap_modifier_on_hold",
            key = usage_name(usage & 0x7f),
            modifier = usage_name(FIRST_MODIFIER + (modifier & 7))
        ),
        Action::TapHoldLayer { layer, usage } => tr!(
            "keycode.key_on_tap_layer_layer_on_hold",
            key = usage_name(usage & 0x7f),
            layer = u16::from(layer) + 1
        ),
        Action::Macro(n) => tr!("keycode.macro_number", number = u16::from(n) + 1),
        Action::MultiAction(n) => tr!("keycode.multi_action_number", number = u16::from(n) + 1),
        Action::AutoShift(usage) => tr!("keycode.key_with_auto_shift", key = usage_name(usage)),
        Action::Special(s) => special_name(s).into(),
        Action::Unknown(code) => tr!("keycode.key_code_code", code = code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_actions_have_a_distinct_range() {
        let desktop: Vec<_> = GROUPS
            .iter()
            .copied()
            .flatten()
            .filter(|s| keys::DESKTOP_ACTIONS.contains(&s.code))
            .map(|s| (s.name, s.code))
            .collect();
        assert_eq!(desktop, [("Overlay", keys::OVERLAY)]);
        for code in keys::DESKTOP_ACTIONS {
            if code == keys::OVERLAY {
                assert!(matches!(decode(code), Action::Special(s) if s.code == code));
            } else {
                assert_eq!(decode(code), Action::Unknown(code));
            }
        }
    }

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
        assert!(matches!(decode(17152), Action::Special(s) if s.label == "Next"));
        assert!(matches!(decode(0x48e9), Action::Special(s) if s.label == "Vol+"));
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
    fn keycap_captions_omit_the_separator_and_keep_slash_keys() {
        assert_eq!(describe(224).label, "L Ctrl");
        assert_eq!(describe(228).label, "R Ctrl");
        assert_eq!(describe(tap_hold_modifier(0, 4)).caption(), "Ctrl");
        assert_eq!(describe(tap_hold_modifier(4, 4)).caption(), "R Ctrl");
        assert_eq!(describe(226).label, "L Alt");
        assert_eq!(describe(230).label, "R Alt");
        assert_eq!(name(230), "Right Alt");
        assert_eq!(name(key(4, RIGHT_ALT)), "Right Alt + A");
        assert_eq!(describe(tap_hold_modifier(2, 4)).caption(), "Alt");
        assert_eq!(describe(tap_hold_modifier(6, 4)).caption(), "R Alt");
        let shift_slash = describe(tap_hold_modifier(1, 56));
        assert_eq!(shift_slash.caption(), "Shift");
        assert_eq!(shift_slash.label, "/");
        assert_eq!(describe(tap_hold_layer(2, 40)).caption(), "L3");
        assert_eq!(
            describe(tap_hold_modifier(7, 17)).caption(),
            describe(231).label
        );
        assert_eq!(describe(17451).caption(), "Shift To");
    }

    #[test]
    fn modifier_chords_show_once_and_keep_distinct_keys() {
        for (code, label) in [
            (0x1be1, "Hyper"),
            (0x0be1, "Meh"),
            (0x13e1, "Hyper"),
            (0x03e1, "Meh"),
            (0x0be3, "Hyper"),
        ] {
            assert_eq!(describe(code), legend("", label));
            assert_eq!(name(code), label);
            let Action::Key { usage, mods } = decode(code) else {
                panic!()
            };
            assert_eq!(key(usage, mods), code);
        }
        assert_eq!(describe(0x1b04), legend("Hyper+", "A"));
        assert_eq!(describe(0x0be5), legend("Meh+", "R Shift"));
        assert_eq!(describe(0x1be6), legend("Hyper+", "R Alt"));
        assert_eq!(describe(225), legend("", "L Shift"));
    }

    #[test]
    fn shifted_symbols_match_typed_text_and_preserve_shortcuts() {
        for symbol in "!@#$%^&*()_+{}|:\"~<>?".chars() {
            let (usage, shifted) = crate::model::text::usage(symbol).unwrap();
            assert!(shifted);
            let code = usage | SHIFT;
            assert_eq!(describe(code), legend("", symbol));
            assert_eq!(name(code), symbol.to_string());
        }
        assert_eq!(describe(key(30, SHIFT | CTRL)), legend("S+C+", "1"));
        assert_eq!(describe(key(4, SHIFT)), legend("S+", "A"));
        assert_eq!(describe(key(44, SHIFT)), legend("S+", "Space"));
    }

    #[test]
    fn action_legends_keep_both_assignments_and_mark_extra_gestures() {
        let bang = key(30, SHIFT);
        let question = key(56, SHIFT);
        assert_eq!(describe_actions([bang, 0, 0, 0, 0]), describe(bang));
        assert_eq!(
            describe_actions([bang, 230, 0, 0, 0]),
            legend("R Alt /", "!")
        );
        assert_eq!(
            describe_actions([bang, question, 0, 0, 0]),
            legend("? /", "!")
        );
        assert_eq!(
            describe_actions([key(4, CTRL), MACRO, 0, 0, 0]),
            legend("Macro 1 /", "C+A")
        );
        for i in 2..5 {
            let mut slots = [question, 224, 0, 0, 0];
            slots[i] = 4;
            assert_eq!(describe_actions(slots), legend("Multi", "?"));
        }
    }

    #[test]
    fn legends_and_names() {
        let bluetooth = describe(hid_reports::names::BLUETOOTH_PAIRING);
        assert_eq!(bluetooth.caption(), "");
        assert_eq!(bluetooth.compact(), "BT1");
        assert_eq!(describe(0), Legend::default());
        assert_eq!(describe(4).label, "A");
        assert_eq!(describe(42).label, "Backspace");
        assert_eq!(
            describe(tap_hold_modifier(1, 42)),
            legend("Shift /", "Backspace")
        );
        assert_eq!(describe(69).label, "F12");
        assert_eq!(describe(104).label, "F13");
        assert_eq!(describe(39).label, "0");
        assert_eq!(describe(4 + 256 + 2048), legend("S+C+", "A"));
        assert_eq!(describe(4 + 2816), legend("Meh+", "A"));
        assert_eq!(describe(17451), legend("Shift To", "L2"));
        assert_eq!(describe(49425 + 44), legend("Shift /", "Space"));
        assert_eq!(describe(53853), legend("Macro", "2"));
        assert_eq!(name(4 + 256), "Control + A");
        assert_eq!(name(49425 + 44), "Space on tap, Left Shift on hold");
        assert_eq!(name(17492), "Move to layer 1");
        assert_eq!(name(22733), "Play or pause");
    }
}

#[test]
fn mouse_legends_distinguish_movement_clicks_and_scrolling_on_shared_keys() {
    for (movement, arrow) in MOUSE_MOVE.iter().zip(["↑", "↓", "←", "→"]) {
        assert_eq!(describe(movement.code).top, "Mouse");
        let hold = describe_actions([4, movement.code, 0, 0, 0]);
        assert_eq!(hold.top, format!("Mouse {arrow} /"));
        assert_eq!(hold.label, "A");
        let tap = describe_actions([movement.code, 225, 0, 0, 0]);
        assert_eq!(tap.label, format!("Mouse {arrow}"));
    }
    assert_eq!(describe(20545).compact(), "Click Left");
    assert_eq!(describe(20484).compact(), "Mouse Left");
    assert_eq!(describe(20500).compact(), "Scroll Left");
}

#[test]
fn arrow_icons_stay_on_keys_and_use_names_in_text() {
    assert_eq!(describe(80).label, "←");
    assert_eq!(describe(80 | CTRL).compact(), "C+Left");
    assert_eq!(describe(tap_hold_modifier(1, 82)).compact(), "Shift/Up");
    let both = describe_actions([80, 20500, 0, 0, 0]);
    assert_eq!(both.label, "←");
    assert_eq!(both.caption(), "Scroll ←");
    assert_eq!(both.compact(), "Scroll Left/Left");
}
