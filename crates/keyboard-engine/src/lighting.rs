pub const EFFECT_BOUNDARY: u8 = 11 - 3;
pub const RETRY_LAYERS: u8 = 28;
pub const SLEEP: u8 = 4;
pub const BRIGHTNESS: u8 = 20;
pub const DEFAULT_LEVELS: [[u8; 2]; 2] = [[255; 2], [125; 2]];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    Palette(u8),
    Keys(u8),
    Underglow(u8),
    Brightness,
    Mode,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
}

impl Direction {
    pub fn select(self, mode: u8) -> u8 {
        match self {
            Self::Next if mode >= EFFECT_BOUNDARY - 1 => 0,
            Self::Next => mode + 1,
            Self::Previous if mode == 0 => EFFECT_BOUNDARY,
            Self::Previous => mode - 1,
        }
    }
}

#[repr(C, align(4))]
pub struct Lighting {
    pub palette: [u8; 64],
    pub colors: [u8; crate::geometry::COLORS],
    pub brightness: [u8; 2],
    pub wireless: [u8; 2],
    pub mode: u8,
    pub layer: u8,
    pub fade: bool,
    pub disabled: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            palette: [0; 64],
            colors: [0; crate::geometry::COLORS],
            brightness: DEFAULT_LEVELS[0],
            wireless: DEFAULT_LEVELS[1],
            mode: 0,
            layer: 0,
            fade: false,
            disabled: false,
        }
    }
}

impl Lighting {
    pub fn brightness_payload(
        [wired, wireless]: [[u8; 2]; 2],
        both_wired: bool,
        enabled: bool,
    ) -> [u8; 4] {
        let [keys, glow] = if !enabled {
            [0, 0]
        } else if both_wired {
            wired
        } else {
            wireless
        };
        [keys, glow, 0, 1]
    }

    pub fn mode_available(&self) -> bool {
        !self.disabled || self.mode >= EFFECT_BOUNDARY
    }
}
