mod legacy;

use super::Reply;
use crate::keyboard::idle::{SLEEP_SECONDS, WIRED_SECONDS, WIRELESS_SECONDS};
pub(super) use legacy::Theme;

struct Scalar {
    name: &'static str,
    initial: u16,
    min: u16,
    max: u16,
    byte: bool,
}

const fn scalar(name: &'static str, initial: u16, min: u16, max: u16) -> Scalar {
    Scalar {
        name,
        initial,
        min,
        max,
        byte: false,
    }
}

const fn byte(name: &'static str, initial: u8) -> Scalar {
    Scalar {
        byte: true,
        ..scalar(name, initial as u16, 0, u8::MAX as u16)
    }
}

const FIELDS: &[Scalar] = &[
    scalar("combos.window", 10, 5, 500),
    scalar("combos.idleTime", 100, 0, 1000),
    scalar("capsword.enabled", 1, 0, 1),
    scalar("capsword.timeout", 5000, 0, 30000),
    scalar("capsword.continuation", 7, 0, 7),
    scalar("autoshift.enabled", 1, 0, 1),
    scalar("autoshift.timeout", 175, 50, 2000),
    scalar("qukeys.holdTimeout", 250, 0, 65535),
    byte("qukeys.overlapThreshold", 80),
    byte("qukeys.minimumHoldTime", 50),
    byte("qukeys.minimumPriorInterval", 75),
    scalar("superkeys.waitfor", 500, 0, 65535),
    scalar("superkeys.timeout", 144, 0, 65535),
    byte("superkeys.repeat", 20),
    scalar("superkeys.holdstart", 236, 0, 65535),
    byte("superkeys.overlap", 80),
    byte("led.brightness", 255),
    byte("led.brightnessUG", 255),
    byte("led.brightness.wireless", 125),
    byte("led.brightnessUG.wireless", 125),
    byte("led.fade", 0),
    scalar("idleleds.true_sleep", 0, 0, 1),
    scalar("idleleds.true_sleep_time", SLEEP_SECONDS, 0, 65535),
    scalar("idleleds.time_limit", WIRED_SECONDS, 0, 65535),
    scalar("idleleds.wireless", WIRELESS_SECONDS, 0, 65535),
    byte("mouse.speed", 1),
    scalar("mouse.speedDelay", 1, 0, 65535),
    byte("mouse.accelSpeed", 1),
    scalar("mouse.accelDelay", 64, 0, 65535),
    byte("mouse.wheelSpeed", 1),
    scalar("mouse.wheelDelay", 50, 0, 65535),
    byte("mouse.speedLimit", 127),
    byte("wireless.battery.savingMode", 0),
    byte("wireless.rf.power", 0),
    scalar("wireless.rf.channelHop", 0, 0, u16::MAX),
];

#[repr(C, align(4))]
pub(super) struct Settings {
    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    pub(super) repairs: super::image::boot::Repairs,
    pub(super) macros: [u8; 2048],
    pub(super) colors: [u8; 1780],
    pub(super) palette: [u8; 64],
    pub(super) superkeys: [u16; 774],
    pub(super) mode: u8,
    pub(super) leds_disabled: bool,
    values: [u16; FIELDS.len()],
    pub(super) combos: [u16; 289],
    leds: legacy::Leds,
}

impl Default for Settings {
    fn default() -> Self {
        let mut combos = [0; 289];
        for item in combos[1..].as_chunks_mut::<9>().0 {
            item[..6].fill(255);
        }
        Self {
            #[cfg(any(feature = "host-model", feature = "settings-replay"))]
            repairs: Default::default(),
            mode: 0,
            leds_disabled: false,
            values: core::array::from_fn(|i| FIELDS[i].initial),
            combos,
            superkeys: [0; 774],
            macros: [0; 2048],
            palette: [0; 64],
            colors: [0; 1780],
            leds: legacy::Leds::default(),
        }
    }
}

impl Settings {
    pub(super) fn mirror_minimum_hold(&mut self) {
        const HOLD: usize = Settings::scalar_index("qukeys.minimumHoldTime");
        const OVERLAP: usize = Settings::scalar_index("superkeys.overlap");
        self.values[OVERLAP] = self.values[HOLD];
        self.check_superkeys();
    }

    pub(super) fn check_superkeys(&mut self) {
        const HOLD: usize = Settings::scalar_index("superkeys.holdstart");
        if self.values[HOLD] != u16::MAX {
            return;
        }
        const GROUP: [usize; 5] = [
            Settings::scalar_index("superkeys.waitfor"),
            Settings::scalar_index("superkeys.timeout"),
            Settings::scalar_index("superkeys.repeat"),
            HOLD,
            Settings::scalar_index("superkeys.overlap"),
        ];
        for i in GROUP {
            self.values[i] = FIELDS[i].initial;
        }
        #[cfg(any(feature = "host-model", feature = "settings-replay"))]
        {
            self.repairs.reset_delay = true;
        }
    }

    pub(super) fn brightness(&self) -> [[u8; 2]; 2] {
        const CHANNELS: [[usize; 2]; 2] = [
            [
                Settings::scalar_index("led.brightness"),
                Settings::scalar_index("led.brightnessUG"),
            ],
            [
                Settings::scalar_index("led.brightness.wireless"),
                Settings::scalar_index("led.brightnessUG.wireless"),
            ],
        ];
        CHANNELS.map(|pair| pair.map(|index| self.values[index] as u8))
    }

    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    pub(super) fn restore_scalar(&mut self, index: usize, value: u16) -> bool {
        if !Self::accepts_scalar(index, value) {
            return false;
        }
        self.values[index] = value;
        true
    }

    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    pub(super) fn accepts_scalar(index: usize, value: u16) -> bool {
        let field = &FIELDS[index];
        (field.min..=field.max).contains(&value)
    }

    pub(super) const COUNT: usize = FIELDS.len();

    pub(super) const fn scalar_index(name: &str) -> usize {
        let bytes = name.as_bytes();
        let mut i = 0;
        while i < FIELDS.len() {
            let candidate = FIELDS[i].name.as_bytes();
            if candidate.len() == bytes.len() {
                let mut j = 0;
                while j < bytes.len() && bytes[j] == candidate[j] {
                    j += 1;
                }
                if j == bytes.len() {
                    return i;
                }
            }
            i += 1;
        }
        panic!("unknown scalar setting")
    }

    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    pub(super) fn reset_scalar(&mut self, name: &str) {
        let index = Self::scalar_index(name);
        self.values[index] = FIELDS[index].initial;
    }

    pub(super) fn field(index: usize) -> Option<(&'static str, u16, u16)> {
        FIELDS.get(index).map(|f| (f.name, f.min, f.max))
    }

    pub(super) fn set_scalar_at(&mut self, index: usize, value: u16) {
        self.values[index] = value;
    }

    pub(super) fn scalar_at(&self, index: usize) -> u16 {
        self.values[index]
    }

    #[cfg(all(test, feature = "host-model"))]
    pub(super) fn value(&self, name: &str) -> u16 {
        self.values[FIELDS.iter().position(|f| f.name == name).unwrap()]
    }

    pub(super) fn handles(name: &str) -> bool {
        matches!(
            name,
            "combos.map"
                | "superkeys.map"
                | "macros.map"
                | "macros.memory"
                | "palette"
                | "colormap.map"
                | "led.theme"
                | "led.mode"
                | "led.at"
                | "led.setAll"
        ) || FIELDS.iter().any(|f| f.name == name)
    }

    pub(super) fn command(&mut self, name: &str, args: &[u16], out: &mut Reply) -> bool {
        match name {
            "combos.map" if (1..=289).contains(&args.len()) => {
                crate::combos::upload(&mut self.combos, args[0], &args[1..]);
            }
            "superkeys.map" if args.len() <= self.superkeys.len() => {
                self.superkeys[..args.len()].copy_from_slice(args);
            }
            "macros.memory" if args.is_empty() => out.number(self.macros.len() as u16),
            "led.mode" => match args {
                [] => out.number(self.mode.into()),
                &[id] if (id as u8) <= 10 => self.mode = id as u8,
                _ => return false,
            },
            "led.at" => match args {
                &[i @ 0..=255] => out.values(self.leds.read(i as usize)),
                [i @ 0..=255, rgb @ ..] if rgb.len() == 3 && rgb.iter().all(|&v| v <= 255) => self
                    .leds
                    .write(*i as usize, core::array::from_fn(|j| rgb[j] as u8)),
                _ => return false,
            },
            "led.setAll" if args.len() == 3 && args.iter().all(|&v| v <= 255) => {
                self.leds.fill(core::array::from_fn(|i| args[i] as u8))
            }
            _ => {
                let Some(i) = FIELDS.iter().position(|f| f.name == name) else {
                    return false;
                };
                let f = &FIELDS[i];
                match args {
                    [] => out.number(self.values[i]),
                    [_] if name == "superkeys.waitfor" && self.values[i] >= 2000 => return false,
                    &[v] if matches!(
                        name,
                        "autoshift.enabled" | "capsword.enabled" | "idleleds.true_sleep"
                    ) =>
                    {
                        self.values[i] = u16::from(v as u8 != 0)
                    }
                    &[v] if name == "capsword.continuation" => self.values[i] = v & f.max,
                    &[v] if matches!(
                        name,
                        "combos.window"
                            | "combos.idleTime"
                            | "autoshift.timeout"
                            | "capsword.timeout"
                    ) =>
                    {
                        self.values[i] = v.clamp(f.min, f.max)
                    }
                    &[v] if f.byte => self.values[i] = u16::from(v as u8),
                    &[v] if (f.min..=f.max).contains(&v) => self.values[i] = v,
                    &[lo, hi]
                        if matches!(
                            name,
                            "qukeys.holdTimeout"
                                | "mouse.speedDelay"
                                | "mouse.accelDelay"
                                | "mouse.wheelDelay"
                        ) && lo <= 255
                            && hi <= 255 =>
                    {
                        self.values[i] = u16::from_le_bytes([lo as u8, hi as u8])
                    }
                    _ => return false,
                }
            }
        }
        true
    }
}
