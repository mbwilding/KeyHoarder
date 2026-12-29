//! Typed keyboard settings. Numeric indices are local to a board's configuration protocol.

use crate::{Rejected, support::Support};
#[cfg(settings_lighting)]
use keyboard_engine::lighting::DEFAULT_LEVELS;
pub use keyboard_engine::{
    gestures::TapHold,
    pointer::Mouse,
    shift::{AutoShift, CapsWord},
};
use keyboards::Keyboard;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chords {
    pub window_ms: u16,
    pub idle_ms: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightingProfile {
    pub key_brightness: u8,
    #[cfg(settings_underglow)]
    pub underglow_brightness: u8,
    pub idle_timeout_s: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lighting {
    pub bluetooth_colours: bool,
    #[cfg(settings_animations)]
    pub animation_speed_percent: u8,
    pub wired: LightingProfile,
    #[cfg(settings_wireless_lighting)]
    pub wireless: LightingProfile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Power {
    pub sleep_enabled: bool,
    pub sleep_delay_s: u16,
    pub battery_saving_mode: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rf {
    pub transmit_power: u8,
    pub channel_hop: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    #[cfg(settings_chords)]
    pub chords: Chords,
    #[cfg(settings_caps_word)]
    pub caps_word: CapsWord,
    pub auto_shift: AutoShift,
    #[cfg(settings_multi)]
    pub tap_hold: TapHold,
    #[cfg(settings_lighting)]
    pub lighting: Lighting,
    #[cfg(settings_battery)]
    pub power: Power,
    #[cfg(settings_mouse)]
    pub mouse: Mouse,
    #[cfg(settings_rf)]
    pub rf: Rf,
}

impl Settings {
    pub const DEFAULT: Self = Self {
        #[cfg(settings_chords)]
        chords: Chords {
            window_ms: keyboard_engine::chords::DEFAULT_WINDOW_MS,
            idle_ms: 100,
        },
        #[cfg(settings_caps_word)]
        caps_word: CapsWord::DEFAULT,
        auto_shift: AutoShift::DEFAULT,
        #[cfg(settings_multi)]
        tap_hold: TapHold::DEFAULT,
        #[cfg(settings_lighting)]
        lighting: Lighting {
            bluetooth_colours: true,
            #[cfg(settings_animations)]
            animation_speed_percent: 100,
            wired: LightingProfile {
                key_brightness: DEFAULT_LEVELS[0][0],
                #[cfg(settings_underglow)]
                underglow_brightness: DEFAULT_LEVELS[0][1],
                idle_timeout_s: keyboard_engine::keyboard::idle::WIRED_SECONDS,
            },
            #[cfg(settings_wireless_lighting)]
            wireless: LightingProfile {
                key_brightness: DEFAULT_LEVELS[1][0],
                #[cfg(settings_underglow)]
                underglow_brightness: DEFAULT_LEVELS[1][1],
                idle_timeout_s: keyboard_engine::keyboard::idle::WIRELESS_SECONDS,
            },
        },
        #[cfg(settings_battery)]
        power: Power {
            sleep_enabled: keyboard_engine::keyboard::idle::SLEEP_ENABLED,
            sleep_delay_s: keyboard_engine::keyboard::idle::SLEEP_SECONDS,
            battery_saving_mode: 1,
        },
        #[cfg(settings_mouse)]
        mouse: Mouse::DEFAULT,
        #[cfg(settings_rf)]
        rf: Rf {
            transmit_power: 0,
            channel_hop: 0,
        },
    };

    pub fn brightness(&self) -> [[u8; 2]; 2] {
        #[cfg(settings_lighting)]
        let wired = self.lighting.wired.brightness();
        #[cfg(not(settings_lighting))]
        let wired = [0; 2];
        #[cfg(settings_wireless_lighting)]
        let wireless = self.lighting.wireless.brightness();
        #[cfg(not(settings_wireless_lighting))]
        let wireless = [0; 2];
        [wired, wireless]
    }
}

#[cfg(settings_lighting)]
impl LightingProfile {
    fn brightness(self) -> [u8; 2] {
        #[cfg(settings_underglow)]
        let strip = self.underglow_brightness;
        #[cfg(not(settings_underglow))]
        let strip = 0;
        [self.key_brightness, strip]
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

macro_rules! fields {
    ($($number:literal $id:ident $([$gate:ident])? => $group:ident $(.$member:ident)+, $min:literal..=$max:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Field { $($id = $number,)* }

        impl Field {
            pub const ALL: &[Self] = &[$(Self::$id,)*];

            pub const fn from_id(id: u8) -> Option<Self> {
                match id { $($number => Some(Self::$id),)* _ => None }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|field| field.name() == name)
            }

            pub const fn path(self) -> &'static [&'static str] {
                match self { $(Self::$id => &[stringify!($group), $(stringify!($member)),+],)* }
            }

            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$id => concat!(stringify!($group), $(".", stringify!($member)),+),)*
                }
            }

            pub const fn range(self) -> (u16, u16) {
                match self { $(Self::$id => ($min, $max),)* }
            }

            pub fn get(self, settings: &Settings) -> u16 {
                match self {
                    $( $(#[cfg($gate)])? Self::$id => settings.$group$(.$member)+ as u16,
                       $(#[cfg(not($gate))] Self::$id => 0,)? )*
                }
            }

            pub fn set(self, settings: &mut Settings, value: u16) -> Result<(), Rejected> {
                let (min, max) = self.range();
                if !(min..=max).contains(&value) {
                    return Err(Rejected);
                }
                match self {
                    $( $(#[cfg($gate)])? Self::$id => settings.$group$(.$member)+ = Value::from_wire(value),
                       $(#[cfg(not($gate))] Self::$id => return Err(Rejected),)? )*
                }
                Ok(())
            }
        }
    };
}

trait Value {
    fn from_wire(value: u16) -> Self;
}

impl Value for bool {
    fn from_wire(value: u16) -> Self {
        value != 0
    }
}
impl Value for u8 {
    fn from_wire(value: u16) -> Self {
        value as u8
    }
}
impl Value for u16 {
    fn from_wire(value: u16) -> Self {
        value
    }
}

fields! {
    0 ChordWindow [settings_chords] => chords.window_ms, 5..=500;
    1 ChordIdle [settings_chords] => chords.idle_ms, 0..=1000;
    2 CapsWordEnabled [settings_caps_word] => caps_word.enabled, 0..=1;
    3 CapsWordIdleTimeout [settings_caps_word] => caps_word.idle_timeout_ms, 0..=30000;
    4 ContinueOnDigits [settings_caps_word] => caps_word.continue_on_digits, 0..=1;
    32 ContinueOnBackspace [settings_caps_word] => caps_word.continue_on_backspace, 0..=1;
    5 AutoShiftEnabled => auto_shift.enabled, 0..=1;
    6 AutoShiftHold => auto_shift.hold_ms, 50..=2000;
    7 HoldTime [settings_multi] => tap_hold.hold_ms, 0..=65535;
    8 DoubleTapWindow [settings_multi] => tap_hold.double_tap_ms, 0..=65535;
    9 Overlap [settings_multi] => tap_hold.overlap_percent, 0..=100;
    10 MinimumHold [settings_multi] => tap_hold.minimum_hold_ms, 0..=255;
    11 TypingProtection [settings_multi] => tap_hold.typing_protection_ms, 0..=255;
    12 WiredKeys [settings_lighting] => lighting.wired.key_brightness, 0..=255;
    13 WiredUnderglow [settings_underglow] => lighting.wired.underglow_brightness, 0..=255;
    14 WirelessKeys [settings_wireless_lighting] => lighting.wireless.key_brightness, 0..=255;
    15 WirelessUnderglow [settings_wireless_underglow] => lighting.wireless.underglow_brightness, 0..=255;
    17 SleepEnabled [settings_battery] => power.sleep_enabled, 0..=1;
    18 SleepDelay [settings_battery] => power.sleep_delay_s, 0..=65535;
    19 WiredIdle [settings_lighting] => lighting.wired.idle_timeout_s, 0..=65535;
    20 WirelessIdle [settings_wireless_lighting] => lighting.wireless.idle_timeout_s, 0..=65535;
    21 MouseSpeed [settings_mouse] => mouse.speed, 0..=127;
    22 MouseRepeat [settings_mouse] => mouse.repeat_ms, 0..=65535;
    23 MouseAcceleration [settings_mouse] => mouse.acceleration, 0..=255;
    24 MouseAccelerationInterval [settings_mouse] => mouse.acceleration_interval_ms, 0..=65535;
    25 ScrollSpeed [settings_mouse] => mouse.scroll_speed, 0..=127;
    26 ScrollRepeat [settings_mouse] => mouse.scroll_repeat_ms, 0..=65535;
    27 MouseMaxSpeed [settings_mouse] => mouse.max_speed, 0..=255;
    28 BatterySaving [settings_battery] => power.battery_saving_mode, 0..=255;
    29 TransmitPower [settings_rf] => rf.transmit_power, 0..=2;
    30 ChannelHop [settings_rf] => rf.channel_hop, 0..=65535;
    31 AnimationSpeed [settings_animations] => lighting.animation_speed_percent, 25..=200;
    33 BluetoothColours [settings_lighting] => lighting.bluetooth_colours, 0..=1;
}

impl Field {
    pub const fn supported(self, board: &Keyboard) -> bool {
        use Field::*;
        let f = Support::for_board(board);
        match self {
            ChordWindow | ChordIdle => f.chords,
            HoldTime | DoubleTapWindow | Overlap | MinimumHold | TypingProtection => f.multi,
            MouseSpeed
            | MouseRepeat
            | MouseAcceleration
            | MouseAccelerationInterval
            | ScrollSpeed
            | ScrollRepeat
            | MouseMaxSpeed => f.mouse,
            WiredKeys | WiredIdle => f.lighting,
            BluetoothColours => f.lighting && board.features.bluetooth,
            AnimationSpeed => f.animations,
            WiredUnderglow => f.underglow,
            WirelessKeys | WirelessIdle => f.wireless_lighting,
            WirelessUnderglow => f.wireless_underglow,
            SleepEnabled | SleepDelay | BatterySaving => f.battery,
            TransmitPower | ChannelHop => f.rf,
            CapsWordEnabled | CapsWordIdleTimeout | ContinueOnDigits | ContinueOnBackspace => {
                f.caps_word
            }
            AutoShiftEnabled | AutoShiftHold => true,
        }
    }

    pub const fn brightness(self) -> bool {
        matches!(
            self,
            Self::WiredKeys | Self::WiredUnderglow | Self::WirelessKeys | Self::WirelessUnderglow
        )
    }
}

pub const SCHEMA: Schema = Schema::for_board(&keyboards::BOARD);

#[derive(Clone, Copy)]
pub struct Schema {
    fields: [Field; Field::ALL.len()],
    len: usize,
}

impl Schema {
    pub const fn for_board(board: &Keyboard) -> Self {
        let mut schema = Self {
            fields: [Field::ALL[0]; Field::ALL.len()],
            len: 0,
        };
        let mut i = 0;
        while i < Field::ALL.len() {
            let field = Field::ALL[i];
            if field.supported(board) {
                schema.fields[schema.len] = field;
                schema.len += 1;
            }
            i += 1;
        }
        schema
    }

    pub const fn fields(&self) -> &[Field] {
        self.fields.split_at(self.len).0
    }

    pub const fn field(&self, index: usize) -> Option<Field> {
        if index < self.len {
            Some(self.fields[index])
        } else {
            None
        }
    }

    pub fn info(&self, index: usize) -> Option<(&'static str, u16, u16)> {
        let field = self.field(index)?;
        let (min, max) = field.range();
        Some((field.name(), min, max))
    }
}
