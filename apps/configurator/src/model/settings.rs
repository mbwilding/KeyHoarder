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
            Self::TapHold => tr!("settings.tap_and_hold"),
            Self::AutoShift => tr!("settings.auto_shift"),
            Self::Chords => tr!("settings.chords"),
            Self::CapsWord => tr!("settings.caps_word"),
            Self::Mouse => tr!("settings.mouse"),
            Self::Wired => tr!("settings.wired"),
            Self::Wireless => tr!("settings.wireless"),
            Self::Lighting => tr!("settings.lighting"),
            Self::Battery => tr!("settings.battery"),
            Self::Radio => tr!("settings.radio"),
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
    Choice([&'static str; 3]),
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
    Field::ChordWindow,
    Field::ChordIdle,
    Field::AutoShiftEnabled,
    Field::AutoShiftHold,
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
    Field::BluetoothColours,
    Field::AnimationSpeed,
    Field::BatterySaving,
    Field::SleepEnabled,
    Field::SleepDelay,
    Field::TransmitPower,
    Field::ChannelHop,
];

pub fn setting(field: Field) -> Setting {
    let (section, label, hint, control) = match field {
        Field::HoldTime => (
            TapHold,
            tr!("settings.hold_time"),
            tr!("settings.how_long_to_press_a_key_to"),
            slider(50, 1000, 1, "ms"),
        ),
        Field::DoubleTapWindow => (
            TapHold,
            tr!("settings.double_tap_window"),
            tr!("settings.how_long_a_key_with_more_than"),
            slider(1, 500, 1, "ms"),
        ),
        Field::Overlap => (
            TapHold,
            tr!("settings.key_overlap"),
            tr!("settings.how_much_of_the_next_key_s"),
            slider(0, 100, 1, "%"),
        ),
        Field::MinimumHold => (
            TapHold,
            tr!("settings.minimum_hold"),
            tr!("settings.a_shorter_press_always_counts_as_a"),
            slider(0, 255, 1, "ms"),
        ),
        Field::TypingProtection => (
            TapHold,
            tr!("settings.typing_protection"),
            tr!("settings.treat_a_press_within_this_time_after"),
            slider(0, 255, 1, "ms"),
        ),
        Field::AutoShiftEnabled => (
            AutoShift,
            tr!("settings.auto_shift"),
            tr!("settings.hold_a_letter_number_or_punctuation_key"),
            Control::Toggle,
        ),
        Field::AutoShiftHold => (
            AutoShift,
            tr!("settings.hold_time"),
            tr!("settings.how_long_to_hold_before_the_shifted"),
            slider(50, 2000, 5, "ms"),
        ),
        Field::ChordWindow => (
            Chords,
            tr!("settings.chord_window"),
            tr!("settings.time_allowed_between_the_first_and_last"),
            slider(5, 500, 5, "ms"),
        ),
        Field::ChordIdle => (
            Chords,
            tr!("settings.pause_before_a_chord"),
            tr!("settings.how_long_typing_must_pause_before_a"),
            scaled(0, 1000, 10, 1.0, "ms", Some(tr!("overlay.off"))),
        ),
        Field::CapsWordEnabled => (
            CapsWord,
            tr!("settings.caps_word"),
            tr!("settings.capitalize_one_word_then_turn_off_by"),
            Control::Toggle,
        ),
        Field::CapsWordIdleTimeout => (
            CapsWord,
            tr!("settings.turn_off_after_inactivity"),
            tr!("settings.how_long_caps_word_stays_active_after"),
            scaled(0, 30000, 500, 0.001, "s", Some(tr!("settings.never"))),
        ),
        Field::ContinueOnDigits => (
            CapsWord,
            tr!("settings.continue_on_digits"),
            tr!("settings.keep_caps_word_on_when_typing_numbers"),
            Control::Toggle,
        ),
        Field::ContinueOnBackspace => (
            CapsWord,
            tr!("settings.continue_on_backspace"),
            tr!("settings.keep_caps_word_on_when_correcting_a"),
            Control::Toggle,
        ),
        Field::MouseSpeed => (
            Mouse,
            tr!("settings.mouse_speed"),
            tr!("settings.how_far_the_pointer_moves_with_each"),
            slider(0, 127, 1, ""),
        ),
        Field::MouseRepeat => (
            Mouse,
            tr!("settings.mouse_repeat_delay"),
            tr!("settings.time_between_mouse_movements_while_you_hold"),
            slider(0, 1000, 1, "ms"),
        ),
        Field::MouseAcceleration => (
            Mouse,
            tr!("settings.acceleration"),
            tr!("settings.how_much_pointer_speed_increases_at_each"),
            slider(0, 254, 1, ""),
        ),
        Field::MouseAccelerationInterval => (
            Mouse,
            tr!("settings.acceleration_interval"),
            tr!("settings.how_often_the_mouse_speeds_up_while"),
            slider(0, 1000, 1, "ms"),
        ),
        Field::MouseMaxSpeed => (
            Mouse,
            tr!("settings.maximum_speed"),
            tr!("settings.the_speed_limit_while_holding_a_mouse"),
            slider(0, 255, 1, ""),
        ),
        Field::ScrollSpeed => (
            Mouse,
            tr!("settings.scroll_speed"),
            tr!("settings.how_far_to_scroll_with_each_step"),
            slider(1, 15, 1, ""),
        ),
        Field::ScrollRepeat => (
            Mouse,
            tr!("settings.scroll_repeat_delay"),
            tr!("settings.time_between_scroll_steps_while_you_hold"),
            slider(0, 1000, 1, "ms"),
        ),
        Field::WiredKeys => (
            Wired,
            tr!("settings.key_brightness"),
            tr!("settings.adjust_the_light_behind_the_keys_for"),
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WiredUnderglow => (
            Wired,
            tr!("settings.underglow_brightness"),
            tr!("settings.adjust_the_lights_around_the_keyboard_for"),
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WirelessKeys => (
            Wireless,
            tr!("settings.key_brightness"),
            tr!("settings.adjust_the_light_behind_the_keys_for"),
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WirelessUnderglow => (
            Wireless,
            tr!("settings.underglow_brightness"),
            tr!("settings.adjust_the_lights_around_the_keyboard_for"),
            scaled(0, 255, 1, PERCENT, "%", None),
        ),
        Field::WiredIdle => (
            Wired,
            tr!("settings.lights_off_when_idle"),
            tr!("settings.how_long_the_lights_stay_on_after"),
            scaled(0, 3600, 60, MINUTES, "min", Some(tr!("settings.never"))),
        ),
        Field::WirelessIdle => (
            Wireless,
            tr!("settings.lights_off_when_idle"),
            tr!("settings.how_long_the_lights_stay_on_after"),
            scaled(0, 3600, 60, MINUTES, "min", Some(tr!("settings.never"))),
        ),
        Field::BluetoothColours => (
            Lighting,
            tr!("settings.bluetooth_colours"),
            tr!("settings.bluetooth_colours_hint"),
            Control::Toggle,
        ),
        Field::AnimationSpeed => (
            Lighting,
            tr!("settings.animation_speed"),
            tr!("settings.applies_to_rainbow_wave_rainbow_and_key"),
            slider(25, 200, 5, "%"),
        ),
        Field::BatterySaving => (
            Battery,
            tr!("settings.energy_saving_mode"),
            tr!("settings.ask_the_keyboard_to_reduce_power_use"),
            Control::Toggle,
        ),
        Field::SleepEnabled => (
            Battery,
            tr!("settings.true_sleep"),
            tr!("settings.request_sleep_after_the_wireless_lights_turn"),
            Control::Toggle,
        ),
        Field::SleepDelay => (
            Battery,
            tr!("settings.delay_after_lights_off"),
            tr!("settings.how_long_the_keyboard_waits_before_going"),
            scaled(60, 3600, 60, MINUTES, "min", None),
        ),
        Field::TransmitPower => (
            Radio,
            tr!("settings.transmit_power"),
            tr!("settings.saved_preference_for_the_rf_receiver"),
            Control::Choice([
                tr!("settings.low"),
                tr!("settings.medium"),
                tr!("settings.high"),
            ]),
        ),
        Field::ChannelHop => (Radio, tr!("settings.channel_hopping"), "", Control::Stored),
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
        Control::Toggle => if value != 0 {
            tr!("settings.on")
        } else {
            tr!("overlay.off")
        }
        .into(),
        Control::Choice(names) => names
            .get(usize::from(value))
            .map_or_else(|| value.to_string(), |n| (*n).into()),
        Control::Slider {
            scale, unit, zero, ..
        } => {
            if let (0, Some(zero)) = (value, zero) {
                return zero.into();
            }
            if unit == "min" && !value.is_multiple_of(60) {
                return format!("{}:{:02} min", value / 60, value % 60);
            }
            if unit == "s" && !value.is_multiple_of(100) {
                return format!("{}.{:03} s", value / 1000, value % 1000);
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
        assert_eq!(display(&seconds, 2501), "2.501 s");
        assert_eq!(display(&setting(Field::WiredIdle).control, 61), "1:01 min");
        let percent = setting(Field::WiredKeys).control;
        assert_eq!(display(&percent, 255), "100%");
        assert_eq!(display(&percent, 128), "50.2%");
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
