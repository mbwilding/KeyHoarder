use crate::ui::theme::Palette;
use rune::{Color, El, LineCap, Shape, el};

#[derive(Clone, Copy)]
pub enum Icon {
    Screen,
    Keyboard,
    Layers,
    Macros,
    Media,
    Mouse,
    Wireless,
    Chords,
    Colors,
    Paint,
    Settings,
    AppSettings,
    Firmware,
    Expand,
    Collapse,
    TapHold,
    Shift,
    Caps,
    Lighting,
    Battery,
    Wired,
    Download,
    Tray,
    Restore,
    Reset,
    Record,
    Play,
    Text,
    Special,
    Delay,
    Disabled,
    Info,
    Edit,
    Copy,
    Delete,
    Add,
    Check,
    Close,
    Back,
    Save,
    Undo,
    Refresh,
    Folder,
}

pub(in crate::ui) fn line(path: &str, ink: Color, size: f32) -> El {
    el().size(size, size).shape(
        Shape::new()
            .stroke_svg(path, 1.8, LineCap::Round, ink)
            .view_box(24., 24.),
    )
}

impl Icon {
    pub fn path(self) -> &'static str {
        match self {
            Self::Screen => "M4 4h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V6q0-2 2-2zM12 18v3M8 21h8",
            Self::Keyboard => {
                "M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2zM6 9h.5M10 9h.5M14 9h.5M18 9h.5M6 12h.5M10 12h.5M14 12h.5M18 12h.5M8 15.5h8"
            }
            Self::Layers => "M3 8l9-5 9 5-9 5zM3 12l9 5 9-5M3 16l9 5 9-5",
            Self::Macros => {
                "M6 6h12q2 0 2 2v9q0 2-2 2H6q-2 0-2-2V8q0-2 2-2zM12 3v3M1.5 10v5M22.5 10v5M9 10v1M15 10v1M9 15h6"
            }
            Self::Media => {
                "M9 18V5l10-2v13M3 18a3 3 0 1 0 6 0 3 3 0 0 0-6 0M13 16a3 3 0 1 0 6 0 3 3 0 0 0-6 0"
            }
            Self::Mouse => "M5 10a7 7 0 0 1 14 0v4a7 7 0 0 1-14 0zM12 3v7M5 10h14",
            Self::Wireless => "M2 8Q12 0 22 8M5 12Q12 6 19 12M8 16Q12 12 16 16M12 20h.1",
            Self::Chords => "M3 4h10v10H3zM17 10h4v10H11v-3",
            Self::Colors => {
                "M12 3a9 9 0 1 0 0 18c1.2 0 1.8-1.4 1-2.3-.9-1 0-2.7 1.4-2.7H17a4 4 0 0 0 4-4c0-5-4-9-9-9zM7 12h.3M9.5 8h.3M15 8h.3M17 12h.3"
            }
            Self::Paint => "M4 4h14v6H4zM18 7h3v6h-9v3M10 16h4v5h-4z",
            Self::AppSettings => {
                "M10 2h4l.6 2.4 1.7.7 2.1-1.3 2.8 2.8-1.3 2.1.7 1.7L23 11v2l-2.4.6-.7 1.7 1.3 2.1-2.8 2.8-2.1-1.3-1.7.7L14 22h-4l-.6-2.4-1.7-.7-2.1 1.3-2.8-2.8 1.3-2.1-.7-1.7L1 13v-2l2.4-.6.7-1.7-1.3-2.1 2.8-2.8 2.1 1.3 1.7-.7zM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"
            }
            Self::Settings => {
                "M3 6h4M11 6h10M3 12h10M17 12h4M3 18h4M11 18h10M7 4h4v4H7zM13 10h4v4h-4zM7 16h4v4H7z"
            }
            Self::Firmware => {
                "M5 5h14v14H5zM9 9h6v6H9zM9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"
            }
            Self::Expand => "M9 4H4v5M15 4h5v5M4 15v5h5M20 15v5h-5",
            Self::Collapse => "M4 9h5V4M15 4v5h5M4 15h5v5M20 15h-5v5",
            Self::TapHold => "M3 6h18v12H3zM12 6v12M6 10h3M15 10h3",
            Self::Shift => "M12 3 4 12h4v8h8v-8h4z",
            Self::Caps => "M4 19 9 5l5 14M6 14h6M20 19v-8M17 14l3-3 3 3",
            Self::Lighting => {
                "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2"
            }
            Self::Battery => "M2 7h17v10H2zM22 10v4M6 10v4M10 10v4M14 10v4",
            Self::Wired => "M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4",
            Self::Tray => "M7 5l5 5 5-5M5 12l-3 5v3h20v-3l-3-5M2 16h6l2 2h4l2-2h6",
            Self::Download => "M12 3v12M7 10l5 5 5-5M4 15v5h16v-5",
            Self::Restore => "M12 15V3M7 8l5-5 5 5M4 15v5h16v-5",
            Self::Reset => "M3 4v6h6M3 10a9 9 0 1 1 2 8M12 7v5l3 2",
            Self::Record => {
                "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0"
            }
            Self::Text => "M5 8V5h14v3M12 5v14M8 19h8",
            Self::Special => {
                "M4 20 15 9M14 3l1.2 3.3L18.5 7.5 15.2 8.7 14 12l-1.2-3.3L9.5 7.5l3.3-1.2zM19 14v4M17 16h4"
            }
            Self::Delay => "M12 21a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM12 9v4l3 2M10 2h4",
            Self::Play => "M7 4l13 8-13 8z",
            Self::Disabled => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M6 6l12 12",
            Self::Info => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5M12 8v.1",
            Self::Edit => "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3",
            Self::Copy => "M9 9h11v11H9zM6 15H4V4h11v2",
            Self::Delete => "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10 11v6M14 11v6",
            Self::Add => "M12 5v14M5 12h14",
            Self::Check => "M5 12l5 5L20 6",
            Self::Close => "M6 6l12 12M6 18L18 6",
            Self::Back => "M20 12H4M11 5l-7 7 7 7",
            Self::Save => "M4 4h13l3 3v13H4zM8 4v5h8V4M8 20v-7h8v7",
            Self::Undo => "M9 4 4 9l5 5M4 9h10a6 6 0 0 1 0 12H9",
            Self::Refresh => "M3 4v6h6M3 10a9 9 0 0 1 16-3M21 20v-6h-6M21 14a9 9 0 0 1-16 3",
            Self::Folder => "M3 6h7l2 2h9v11H3zM3 11h18",
        }
    }

    pub fn ink(self, p: &Palette) -> Color {
        match self {
            Self::Disabled | Self::Record | Self::Delete => p.bad,
            Self::Lighting | Self::Edit | Self::Delay | Self::Shift | Self::Special => p.warn,
            Self::Macros
            | Self::Firmware
            | Self::Battery
            | Self::Reset
            | Self::Check
            | Self::Wired
            | Self::Restore
            | Self::Add => p.good,
            Self::Keyboard
            | Self::Wireless
            | Self::Download
            | Self::Expand
            | Self::Collapse
            | Self::TapHold
            | Self::Text => p.good.mix(p.accent_soft, 0.55),
            Self::Media | Self::Colors | Self::Paint | Self::Caps => p.bad.mix(p.accent_soft, 0.45),
            _ => p.accent_soft,
        }
    }

    pub fn draw(self, ink: Color, size: f32) -> El {
        line(self.path(), ink, size)
    }

    pub fn badge(self, p: &Palette, size: f32) -> El {
        let ink = self.ink(p);
        el().size(size, size)
            .center()
            .radius((size * 0.24).round())
            .fill(ink.alpha(0.12))
            .child(self.draw(ink, (size * 0.66).round()))
    }
}

const UP: &str = "M12 19V5M6 11l6-6 6 6";
const DOWN: &str = "M12 5v14M6 13l6 6 6-6";
const LEFT: &str = "M19 12H5M11 6l-6 6 6 6";
const RIGHT: &str = "M5 12h14M13 6l6 6-6 6";

pub(in crate::ui) fn key_path(usage: u8) -> Option<&'static str> {
    Some(match usage {
        40 => "M19 6v7H6M10 9l-4 4 4 4",
        42 => "M3 12l6-7h12v14H9zM12 9l6 6M18 9l-6 6",
        43 => "M3 12h13M10 6l6 6-6 6M21 5v14",
        44 => "M5 10v4h14v-4",
        57 => "M12 4l8 9h-4.5v3h-7v-3H4zM8.5 20h7",
        79 => RIGHT,
        80 => LEFT,
        81 => DOWN,
        82 => UP,
        101 => "M5 7h14M5 12h14M5 17h14",
        225 => "M12 4l8 9h-4.5v6h-7v-6H4z",
        _ => return None,
    })
}

pub(in crate::ui) fn special_path(
    special: &crate::model::keycode::Special,
) -> Option<&'static str> {
    Some(match (special.top, special.label) {
        ("Media", "Play") => "M4 5v14l9-7zM16 6v12M20 6v12",
        ("Media", "Stop") => "M6 6h12v12H6z",
        ("Media", "Prev") => "M6 5v14M18 5 8 12l10 7z",
        ("Media", "Next") => "M18 5v14M6 5l10 7-10 7z",
        ("Media", "Shuf") => {
            "M3 6h3c6 0 6 12 12 12h3l-3-3M21 18l-3 3M3 18h3q2 0 4-3M14 9q2-3 4-3h3l-3-3M21 6l-3 3"
        }
        ("Media", "Mute") => "M3 9h4l5-4v14l-5-4H3zM16 10l5 5M21 10l-5 5",
        ("Media", "Vol-") => "M3 9h4l5-4v14l-5-4H3zM16 12h6",
        ("Media", "Vol+") => "M3 9h4l5-4v14l-5-4H3zM16 12h6M19 9v6",
        ("LED", "Dim" | "Hue−") => "M5 12h14",
        ("LED", "Bright" | "Hue+") => "M5 12h14M12 5v14",
        ("LED", "Layers") => Icon::Layers.path(),
        ("LED", "Solid" | "Red" | "Green" | "Blue") => {
            "M12 3C7 10 5 12 5 15a7 7 0 0 0 14 0c0-3-2-5-7-12Z"
        }
        ("Audio" | "Music", _) => Icon::Media.path(),
        ("LED", "Toggle") => "M9 17q0-2-2-4a7 7 0 1 1 10 0q-2 2-2 4zM10 21h4",
        ("LED", "Prev") => "M10 6l-6 6 6 6M5 12h15",
        ("LED", "Next") => "M14 6l6 6-6 6M19 12H4",
        (_, "Overlay") => Icon::Layers.path(),
        (_, "Flash") => "M14 2 4 14h7l-1 8 10-13h-7z",
        ("Browser", "Back") => "M10 6l-6 6 6 6M5 12h15",
        ("Media", "Eject") => "M4 14l8-10 8 10zM4 18h16",
        ("App", "Calc") => "M5 3h14v18H5zM8 7h8M9 12h.1M15 12h.1M9 16h.1M15 16h.1",
        ("App", "Camera") => "M2 7h6l2-3h4l2 3h6v13H2zM16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
        ("Screen", "Dim") => "M3 5h18v12H3zM8 21h8M9 11h6",
        ("Screen", "Bright") => "M3 5h18v12H3zM8 21h8M9 11h6M12 8v6",
        ("System", "Sleep") => "M20 14A9 9 0 0 1 10 3a9 9 0 1 0 10 11",
        ("System", "Power") => "M12 2v10M7 5a9 9 0 1 0 10 0",
        ("Click", _) | ("Mouse", "Back" | "Fwd") => Icon::Mouse.path(),
        ("Mouse", "Up") | ("Scroll", "Up") => "M6 10l6-6 6 6M12 4v16",
        ("Mouse", "Down") | ("Scroll", "Down") => "M6 14l6 6 6-6M12 20V4",
        ("Mouse", "Left") | ("Scroll", "Left") => "M10 6l-6 6 6 6M5 12h15",
        ("Mouse", "Right") | ("Scroll", "Right") => "M14 6l6 6-6 6M19 12H4",
        ("Batt", "Level") => "M3 7h15v10H3zM18 10h3v4h-3M7 10v4M11 10v4",
        ("", "BT1" | "BT2" | "BT3" | "BT4" | "BT5") => super::BLUETOOTH_ICON,
        _ => return None,
    })
}
