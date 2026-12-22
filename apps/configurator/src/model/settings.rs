//! How each scalar setting is presented. The firmware reports names and ranges; this table adds
//! labels, units and grouping. Settings it does not list appear under Other settings.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    TapHold,
    AutoShift,
    Chords,
    CapsWord,
    Mouse,
    Wired,
    Wireless,
    Lighting,
    Battery,
    Radio,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::TapHold => "Tap and hold",
            Self::AutoShift => "Auto shift",
            Self::Chords => "Chords",
            Self::CapsWord => "Caps Word",
            Self::Mouse => "Mouse keys",
            Self::Wired => "Wired",
            Self::Wireless => "Wireless",
            Self::Lighting => "Lighting",
            Self::Battery => "Battery",
            Self::Radio => "Radio",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// A slider over `min..=max` in steps; shown as `value * scale` with the unit.
    Slider {
        min: u16,
        max: u16,
        step: u16,
        scale: f32,
        unit: &'static str,
        /// What zero means, when it is special.
        zero: Option<&'static str>,
    },
    Stored,
    Toggle,
    Flags(&'static [(u16, &'static str)]),
    Choice(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub name: &'static str,
    pub section: Section,
    pub label: &'static str,
    pub hint: &'static str,
    pub control: Control,
}

const fn slider(min: u16, max: u16, step: u16, unit: &'static str) -> Control {
    Control::Slider {
        min,
        max,
        step,
        scale: 1.0,
        unit,
        zero: None,
    }
}

const fn scaled(
    min: u16,
    max: u16,
    step: u16,
    scale: f32,
    unit: &'static str,
    zero: Option<&'static str>,
) -> Control {
    Control::Slider {
        min,
        max,
        step,
        scale,
        unit,
        zero,
    }
}

const fn setting(
    name: &'static str,
    section: Section,
    label: &'static str,
    hint: &'static str,
    control: Control,
) -> Setting {
    Setting {
        name,
        section,
        label,
        hint,
        control,
    }
}

const PERCENT: f32 = 100.0 / 255.0;
const MINUTES: f32 = 1.0 / 60.0;

use Section::*;

pub const SETTINGS: &[Setting] = &[
    setting(
        "taphold.hold",
        TapHold,
        "Hold time",
        "How long to press a key to trigger its hold action.",
        slider(50, 1000, 1, "ms"),
    ),
    setting(
        "taphold.tapWindow",
        TapHold,
        "Double tap window",
        "How long a key with more than two actions waits for the next press.",
        slider(1, 500, 1, "ms"),
    ),
    setting(
        "taphold.overlap",
        TapHold,
        "Key overlap",
        "How much of the next key's press must fall inside this one for the hold action to win.",
        slider(0, 100, 1, "%"),
    ),
    setting(
        "taphold.minimumHold",
        TapHold,
        "Minimum hold",
        "A shorter press always counts as a tap.",
        slider(0, 255, 1, "ms"),
    ),
    setting(
        "taphold.priorInterval",
        TapHold,
        "Typing protection",
        "Treat a press within this time after another keystroke as a tap.",
        slider(0, 255, 1, "ms"),
    ),
    setting(
        "autoshift.enabled",
        AutoShift,
        "Auto shift",
        "Hold a key a little longer to type its shifted character.",
        Control::Toggle,
    ),
    setting(
        "autoshift.timeout",
        AutoShift,
        "Hold time",
        "How long to hold before the shifted character is typed.",
        slider(50, 2000, 5, "ms"),
    ),
    setting(
        "chords.window",
        Chords,
        "Chord window",
        "Time allowed between the first and last key press in a chord.",
        slider(5, 500, 5, "ms"),
    ),
    setting(
        "chords.idleTime",
        Chords,
        "Pause before a chord",
        "How long typing must pause before a chord can start.",
        scaled(0, 1000, 10, 1.0, "ms", Some("Off")),
    ),
    setting(
        "capsword.enabled",
        CapsWord,
        "Caps Word",
        "Capitalise one word, then turn off by itself.",
        Control::Toggle,
    ),
    setting(
        "capsword.timeout",
        CapsWord,
        "Turn off after inactivity",
        "",
        scaled(0, 30000, 500, 0.001, "s", Some("Never")),
    ),
    setting(
        "capsword.continuation",
        CapsWord,
        "Keep Caps Word active",
        "Choose which keys let you continue typing in capitals.",
        Control::Flags(&[(1, "Digits"), (4, "Backspace")]),
    ),
    setting(
        "mouse.speed",
        Mouse,
        "Pointer speed",
        "",
        slider(0, 127, 1, ""),
    ),
    setting(
        "mouse.speedDelay",
        Mouse,
        "Pointer repeat delay",
        "Time between pointer movements while you hold a direction.",
        slider(0, 1000, 1, "ms"),
    ),
    setting(
        "mouse.accelSpeed",
        Mouse,
        "Acceleration",
        "",
        slider(0, 254, 1, ""),
    ),
    setting(
        "mouse.accelDelay",
        Mouse,
        "Acceleration interval",
        "How often the pointer speeds up while you hold a direction.",
        slider(0, 1000, 1, "ms"),
    ),
    setting(
        "mouse.speedLimit",
        Mouse,
        "Maximum speed",
        "",
        slider(0, 255, 1, ""),
    ),
    setting(
        "mouse.wheelSpeed",
        Mouse,
        "Scroll speed",
        "",
        slider(1, 15, 1, ""),
    ),
    setting(
        "mouse.wheelDelay",
        Mouse,
        "Scroll repeat delay",
        "Time between scroll steps while you hold a scroll key.",
        slider(0, 1000, 1, "ms"),
    ),
    setting(
        "led.brightness",
        Wired,
        "Key brightness",
        "",
        scaled(0, 255, 1, PERCENT, "%", None),
    ),
    setting(
        "led.brightnessUG",
        Wired,
        "Underglow brightness",
        "",
        scaled(0, 255, 1, PERCENT, "%", None),
    ),
    setting(
        "led.brightness.wireless",
        Wireless,
        "Key brightness",
        "",
        scaled(0, 255, 1, PERCENT, "%", None),
    ),
    setting(
        "led.brightnessUG.wireless",
        Wireless,
        "Underglow brightness",
        "",
        scaled(0, 255, 1, PERCENT, "%", None),
    ),
    setting(
        "idleleds.time_limit",
        Wired,
        "Lights off when idle",
        "",
        scaled(0, 3600, 60, MINUTES, "min", Some("Never")),
    ),
    setting(
        "idleleds.wireless",
        Wireless,
        "Lights off when idle",
        "",
        scaled(0, 3600, 60, MINUTES, "min", Some("Never")),
    ),
    setting(
        "led.fade",
        Lighting,
        "Fade between layers",
        "Time for the new layer to reach full brightness.",
        scaled(0, 2000, 50, 1.0, "ms", Some("Instant")),
    ),
    setting(
        "led.speed",
        Lighting,
        "Animation speed",
        "Applies to Rainbow wave, Rainbow and Key trail.",
        slider(25, 200, 5, "%"),
    ),
    setting(
        "wireless.battery.savingMode",
        Battery,
        "Energy saving mode",
        "Ask the keyboard to reduce power use when the battery is low.",
        Control::Toggle,
    ),
    setting(
        "idleleds.true_sleep",
        Battery,
        "True sleep",
        "Request sleep after the wireless lights turn off. Press a key to wake.",
        Control::Toggle,
    ),
    setting(
        "idleleds.true_sleep_time",
        Battery,
        "Delay after lights off",
        "",
        scaled(60, 3600, 60, MINUTES, "min", None),
    ),
    setting(
        "wireless.rf.power",
        Radio,
        "Transmit power",
        "Saved preference for the RF receiver.",
        Control::Choice(&["Low", "Medium", "High"]),
    ),
    setting(
        "wireless.rf.channelHop",
        Radio,
        "Channel hopping",
        "",
        Control::Stored,
    ),
];

pub fn find(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.name == name)
}

/// The value as shown to the user.
pub fn display(control: &Control, value: u16) -> String {
    match *control {
        Control::Stored => String::new(),
        Control::Toggle => if value != 0 { "On" } else { "Off" }.into(),
        Control::Flags(flags) => flags
            .iter()
            .filter_map(|(bit, label)| (value & bit != 0).then_some(*label))
            .collect::<Vec<_>>()
            .join(", "),
        Control::Choice(names) => names
            .get(usize::from(value))
            .map_or_else(|| value.to_string(), |n| (*n).into()),
        Control::Slider {
            scale, unit, zero, ..
        } => {
            if let (0, Some(zero)) = (value, zero) {
                return zero.into();
            }
            let shown = f32::from(value) * scale;
            let number = if (shown - shown.round()).abs() < 0.05 {
                format!("{shown:.0}")
            } else {
                format!("{shown:.1}")
            };
            if unit == "%" {
                format!("{number}%")
            } else if unit.is_empty() {
                number
            } else {
                format!("{number} {unit}")
            }
        }
    }
}

/// The nearest valid value to a slider position in `0.0..=1.0`, inside the firmware's range too.
pub fn at(control: &Control, device: (u16, u16), fraction: f32) -> u16 {
    let Control::Slider { min, max, step, .. } = *control else {
        return device.0;
    };
    let (lo, hi) = (min.max(device.0), max.min(device.1));
    if hi <= lo {
        return lo;
    }
    let raw = f32::from(lo) + fraction.clamp(0.0, 1.0) * f32::from(hi - lo);
    let step = f32::from(step.max(1));
    ((raw / step).round() * step).clamp(lo.into(), hi.into()) as u16
}

pub fn fraction(control: &Control, device: (u16, u16), value: u16) -> f32 {
    let Control::Slider { min, max, .. } = *control else {
        return 0.0;
    };
    let (lo, hi) = (min.max(device.0), max.min(device.1));
    if hi <= lo {
        return 0.0;
    }
    (f32::from(value.clamp(lo, hi)) - f32::from(lo)) / f32::from(hi - lo)
}

/// A plain slider over whatever range the firmware reports.
pub fn generic(min: u16, max: u16) -> Control {
    if (min, max) == (0, 1) {
        Control::Toggle
    } else {
        slider(min, max, 1, "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_sliders_reach_every_firmware_level() {
        for name in [
            "led.brightness",
            "led.brightnessUG",
            "led.brightness.wireless",
            "led.brightnessUG.wireless",
        ] {
            let control = find(name).unwrap().control;
            let range = (0, 255);
            for value in 0..=255 {
                assert_eq!(at(&control, range, fraction(&control, range, value)), value);
                if value != 0 {
                    assert_ne!(display(&control, value), display(&control, value - 1));
                }
            }
        }
    }

    #[test]
    fn every_listed_setting_exists_in_the_firmware_inside_its_range() {
        use keyboard_settings::Model;
        let known: Vec<_> = (0..Model::scalar_count())
            .filter_map(Model::scalar_info)
            .collect();
        for (name, _, _) in &known {
            assert_eq!(
                SETTINGS.iter().filter(|s| s.name == *name).count(),
                1,
                "{name}"
            );
        }
        for s in SETTINGS {
            let (_, min, max) = known
                .iter()
                .find(|k| k.0 == s.name)
                .unwrap_or_else(|| panic!("{} is not a firmware setting", s.name));
            if let Control::Slider {
                min: lo, max: hi, ..
            } = s.control
            {
                assert!(
                    lo >= *min && hi <= *max,
                    "{} leaves the firmware range",
                    s.name
                );
            }
        }
    }

    #[test]
    fn displays_and_snaps() {
        let seconds = find("capsword.timeout").unwrap().control;
        assert_eq!(display(&seconds, 0), "Never");
        assert_eq!(display(&seconds, 5000), "5 s");
        assert_eq!(display(&seconds, 2500), "2.5 s");
        let percent = find("led.brightness").unwrap().control;
        assert_eq!(display(&percent, 255), "100%");
        assert_eq!(
            display(&find("wireless.rf.power").unwrap().control, 2),
            "High"
        );
        assert_eq!(display(&Control::Toggle, 1), "On");
        let step = find("autoshift.timeout").unwrap().control;
        assert_eq!(at(&step, (50, 2000), 0.0), 50);
        assert_eq!(at(&step, (50, 2000), 1.0), 2000);
        assert_eq!(at(&step, (50, 2000), 0.0641), 175);
        assert_eq!(at(&step, (100, 300), 1.0), 300);
        assert!((fraction(&step, (50, 2000), 1025) - 0.5).abs() < 0.001);
        assert_eq!(generic(0, 1), Control::Toggle);
    }
}
