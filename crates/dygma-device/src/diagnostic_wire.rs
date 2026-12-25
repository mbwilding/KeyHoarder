pub const BATTERY_MAGIC: [u8; 4] = *b"BAT1";
pub const BATTERY_SAMPLES: usize = 8;
pub const VERSION: u16 = 2;
pub const LENGTHS: [&str; 9] = ["0", "1", "2", "34", "66", "98", "130", "other", "invalid"];
pub const RTC_MASK: u32 = 0x00ff_ffff;
pub const LIVE_WORDS: usize = 8;
pub const EXTRA_WORDS: usize = 2 * (LIVE_WORDS + 2 * LENGTHS.len());

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Live {
    pub counter: u32,
    pub prescaler: u32,
    pub source: u32,
    pub copy: u32,
    pub status: u32,
    pub requested: u32,
    pub passes: u32,
    pub last_tick: u32,
}

impl Live {
    pub fn words(self) -> [u32; LIVE_WORDS] {
        [
            self.counter,
            self.prescaler,
            self.source,
            self.copy,
            self.status,
            self.requested,
            self.passes,
            self.last_tick,
        ]
    }
}

impl From<[u32; LIVE_WORDS]> for Live {
    fn from(
        [
            counter,
            prescaler,
            source,
            copy,
            status,
            requested,
            passes,
            last_tick,
        ]: [u32; LIVE_WORDS],
    ) -> Self {
        Self {
            counter,
            prescaler,
            source,
            copy,
            status,
            requested,
            passes,
            last_tick,
        }
    }
}

#[cfg(feature = "settings-diagnostics")]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum SettingsPages {
    #[default]
    Unknown,
    ReadFailed,
    Scanned {
        loader: u32,
        blank: [bool; 2],
    },
}
