use crate::keyboard::idle::{SLEEP_SECONDS, WIRED_SECONDS, WIRELESS_SECONDS};

struct Scalar {
    name: &'static str,
    initial: u16,
    min: u16,
    max: u16,
}

const fn scalar(name: &'static str, initial: u16, min: u16, max: u16) -> Scalar {
    Scalar {
        name,
        initial,
        min,
        max,
    }
}

const fn byte(name: &'static str, initial: u8) -> Scalar {
    scalar(name, initial as u16, 0, u8::MAX as u16)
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
    pub(super) macros: [u8; 2048],
    pub(super) colors: [u8; 1780],
    pub(super) palette: [u8; 64],
    pub(super) superkeys: [u16; 774],
    pub(super) mode: u8,
    values: [u16; FIELDS.len()],
    pub(super) combos: [u16; 289],
}

impl Default for Settings {
    fn default() -> Self {
        let mut combos = [0; 289];
        for item in combos[1..].as_chunks_mut::<9>().0 {
            item[..6].fill(255);
        }
        let mut settings = Self {
            mode: 0,
            values: core::array::from_fn(|i| FIELDS[i].initial),
            combos,
            superkeys: [0; 774],
            macros: [0; 2048],
            palette: [0; 64],
            colors: [0; 1780],
        };
        keyboard_engine::layout::default_palette(&mut settings.palette);
        keyboard_engine::layout::default_colors(&mut settings.colors);
        settings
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

    pub(super) fn field(index: usize) -> Option<(&'static str, u16, u16)> {
        FIELDS.get(index).map(|f| (f.name, f.min, f.max))
    }

    pub(super) fn set_scalar_at(&mut self, index: usize, value: u16) {
        self.values[index] = value;
    }

    pub(super) fn scalar_at(&self, index: usize) -> u16 {
        self.values[index]
    }
}
