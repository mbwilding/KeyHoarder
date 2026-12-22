//! Labels, units and controls for the shared keyboard settings.
use keyboard_settings::Field;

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
    Choice(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub field: Field,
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

const PERCENT: f32 = 100.0 / 255.0;
const MINUTES: f32 = 1.0 / 60.0;

use Section::*;

pub const ORDER: &[Field] = &[
    Field::HoldTime,
    Field::DoubleTapWindow,
    Field::Overlap,
    Field::MinimumHold,
    Field::TypingProtection,
    Field::AutoShiftEnabled,
    Field::AutoShiftHold,
    Field::ChordWindow,
    Field::ChordIdle,
    Field::CapsWordEnabled,
    Field::CapsWordIdleTimeout,
    Field::ContinueOnDigits,
    Field::ContinueOnBackspace,
    Field::MouseSpeed,
    Field::MouseRepeat,
    Field::MouseAcceleration,
    Field::MouseAccelerationInterval,
    Field::MouseMaxSpeed,
    Field::ScrollSpeed,
    Field::ScrollRepeat,
    Field::WiredKeys,
    Field::WiredUnderglow,
    Field::WirelessKeys,
    Field::WirelessUnderglow,
    Field::WiredIdle,
    Field::WirelessIdle,
    Field::LayerFade,
    Field::AnimationSpeed,
    Field::BatterySaving,
    Field::SleepEnabled,
    Field::SleepDelay,
    Field::TransmitPower,
    Field::ChannelHop,
];

pub const fn setting(field: Field) -> Setting {
    let (section, label, hint, control) = match field {
        Field::HoldTime => (
            TapHold,
            "Hold time",
            "How long to press a key to trigger its hold action.",
            slider(50, 1000, 1, "ms"),
        ),
        Field::DoubleTapWindow => (
            TapHold,
            "Double tap window",
            "How long a key with more than two actions waits for the next press.",
            slider(1, 500, 1, "ms"),
        ),
        Field::Overlap => (
            TapHold,
            "Key overlap",
            "How much of the next key's press must fall inside this one for the hold action to win.",
            slider(0, 100, 1, "%"),
        ),
        Field::MinimumHold => (
            TapHold,
            "Minimum hold",
            "A shorter press always counts as a tap.",
            slider(0, 255, 1, "ms"),
        ),
        Field::TypingProtection => (
            TapHold,
            "Typing protection",
            "Treat a press within this time after another keystroke as a tap.",
            slider(0, 255, 1, "ms"),
        ),
        Field::AutoShiftEnabled => (
            AutoShift,
            "Auto shift",
            "Hold a key a little longer to type its shifted character.",
            Control::Toggle,
        ),
        Field::AutoShiftHold => (
            AutoShift,
            "Hold time",
            "How long to hold before the shifted character is typed.",
            slider(50, 2000, 5, "ms"),
        ),
        Field::ChordWindow => (
            Chords,
            "Chord window",
            "Time allowed between the first and last key press in a chord.",
            slider(5, 500, 5, "ms"),
        ),
        Field::ChordIdle => (
            Chords,
            "Pause before a chord",
            "How long typing must pause before a chord can start.",
            scaled(0, 1000, 10, 1.0, "ms", Some("Off")),
        ),
        Field::CapsWordEnabled => (
            CapsWord,
            "Caps Word",
            "Capitalise one word, then turn off by itself.",
            Control::Toggle,
        ),
        Field::CapsWordIdleTimeout => (
            CapsWord,
            "Turn off after inactivity",
            "",
            scaled(0, 30000, 500, 0.001, "s", Some("Never")),
        ),
        Field::ContinueOnDigits => (
            CapsWord,
            "Continue on digits",
            "Keep Caps Word on when typing numbers.",
            Control::Toggle,
        ),
        Field::ContinueOnBackspace => (
            CapsWord,
            "Continue on Backspace",
            "Keep Caps Word on when correcting a word.",
            Control::Toggle,
        ),
        Field::MouseSpeed => (Mouse, "Mouse speed", "", slider(0, 127, 1, "")),
        Field::MouseRepeat => (
            Mouse,
            "Mouse repeat delay",
            "Time between mouse movements while you hold a direction.",
            slider(0, 1000, 1, "ms"),
        ),
        Field::MouseAcceleration => (Mouse, "Acceleration", "", slider(0, 254, 1, "")),
        Field::MouseAccelerationInterval => (
            Mouse,
            "Acceleration interval",
            "How often the mouse speeds up while you hold a direction.",
            slider(0, 1000, 1, "ms"),
        ),
        Field::MouseMaxSpeed => (Mouse, "Maximum speed", "", slider(0, 255, 1, "")),
        Field::ScrollSpeed => (Mouse, "Scroll speed", "", slider(1, 15, 1, "")),
        Field::ScrollRepeat => (
            Mouse,
            "Scroll repeat delay",
            "Time between scroll steps while you hold a scroll key.",
            slider(0, 1000, 1, "ms"),
        ),
        Field::WiredKeys => (
            Wired,
            "Key brightness",
            "",
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WiredUnderglow => (
            Wired,
            "Underglow brightness",
            "",
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WirelessKeys => (
            Wireless,
            "Key brightness",
            "",
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WirelessUnderglow => (
            Wireless,
            "Underglow brightness",
            "",
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WiredIdle => (
            Wired,
            "Lights off when idle",
            "",
            scaled(0, 3600, 60, MINUTES, "min", Some("Never")),
        ),
        Field::WirelessIdle => (
            Wireless,
            "Lights off when idle",
            "",
            scaled(0, 3600, 60, MINUTES, "min", Some("Never")),
        ),
        Field::LayerFade => (
            Lighting,
            "Fade between layers",
            "How long each LED takes to blend from its old colour to its new one.",
            scaled(0, 2000, 50, 1.0, "ms", Some("Instant")),
        ),
        Field::AnimationSpeed => (
            Lighting,
            "Animation speed",
            "Applies to Rainbow wave, Rainbow and Key trail.",
            slider(25, 200, 5, "%"),
        ),
        Field::BatterySaving => (
            Battery,
            "Energy saving mode",
            "Ask the keyboard to reduce power use when the battery is low.",
            Control::Toggle,
        ),
        Field::SleepEnabled => (
            Battery,
            "True sleep",
            "Request sleep after the wireless lights turn off. Press a key to wake.",
            Control::Toggle,
        ),
        Field::SleepDelay => (
            Battery,
            "Delay after lights off",
            "",
            scaled(60, 3600, 60, MINUTES, "min", None),
        ),
        Field::TransmitPower => (
            Radio,
            "Transmit power",
            "Saved preference for the RF receiver.",
            Control::Choice(&["Low", "Medium", "High"]),
        ),
        Field::ChannelHop => (Radio, "Channel hopping", "", Control::Stored),
    };
    Setting {
        field,
        section,
        label,
        hint,
        control,
    }
}

/// The value as shown to the user.
pub fn display(control: &Control, value: u16) -> String {
    match *control {
        Control::Stored => String::new(),
        Control::Toggle => if value != 0 { "On" } else { "Off" }.into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_sliders_reach_every_firmware_level() {
        for field in [
            Field::WiredKeys,
            Field::WiredUnderglow,
            Field::WirelessKeys,
            Field::WirelessUnderglow,
        ] {
            let control = setting(field).control;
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
        for &field in Field::ALL {
            assert_eq!(
                ORDER.iter().filter(|&&id| id == field).count(),
                1,
                "{field:?}"
            );
            let (min, max) = field.range();
            if let Control::Slider {
                min: lo, max: hi, ..
            } = setting(field).control
            {
                assert!(lo >= min && hi <= max, "{field:?} outside firmware range");
            }
        }
    }

    #[test]
    fn displays_and_snaps() {
        let seconds = setting(Field::CapsWordIdleTimeout).control;
        assert_eq!(display(&seconds, 0), "Never");
        assert_eq!(display(&seconds, 5000), "5 s");
        assert_eq!(display(&seconds, 2500), "2.5 s");
        let percent = setting(Field::WiredKeys).control;
        assert_eq!(display(&percent, 255), "100%");
        assert_eq!(display(&setting(Field::TransmitPower).control, 2), "High");
        assert_eq!(display(&Control::Toggle, 1), "On");
        let step = setting(Field::AutoShiftHold).control;
        assert_eq!(at(&step, (50, 2000), 0.0), 50);
        assert_eq!(at(&step, (50, 2000), 1.0), 2000);
        assert_eq!(at(&step, (50, 2000), 0.0641), 175);
        assert_eq!(at(&step, (100, 300), 1.0), 300);
        assert!((fraction(&step, (50, 2000), 1025) - 0.5).abs() < 0.001);
    }
}
