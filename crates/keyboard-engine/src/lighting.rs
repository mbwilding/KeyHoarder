mod colors;
pub use colors::ColorMap;

pub use keyboard_lighting::{Animation, Effect, OFF as EFFECT_BOUNDARY, SOLIDS, Timing, rgb_pwm};
pub const DEFAULT_LEVELS: [[u8; 2]; 2] = [[255; 2], [128; 2]];

const KEY_LEDS: usize = {
    let mut span = 0;
    let mut i = 0;
    while i < keyboards::BOARD.keys.len() {
        if let Some(led) = keyboards::BOARD.keys[i].led
            && led as usize >= span
        {
            span = led as usize + 1;
        }
        i += 1;
    }
    span
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indicators {
    pub leds: [u8; KEY_LEDS],
    pub ambient: u8,
}

impl Indicators {
    pub fn new(ambient: u8) -> Self {
        Self {
            leds: [0; KEY_LEDS],
            ambient,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
}

impl Direction {
    pub fn select(self, mode: u8) -> u8 {
        keyboard_lighting::step(
            mode,
            self == Self::Next,
            keyboards::BOARD.features.animations,
        )
    }
}

#[repr(C, align(4))]
pub struct Lighting {
    pub palette: [u8; crate::geometry::PALETTE_BYTES],
    pub colors: ColorMap,
    pub brightness: [u8; 2],
    pub wireless: [u8; 2],
    pub solid: [u8; 4],
    pub mode: u8,
    pub layer: u8,
    pub timing: Timing,
    pub indicators: Option<Indicators>,
    pub disabled: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            palette: [0; crate::geometry::PALETTE_BYTES],
            colors: ColorMap::default(),
            brightness: DEFAULT_LEVELS[0],
            wireless: DEFAULT_LEVELS[1],
            solid: SOLIDS[0],
            mode: 0,
            layer: 0,
            timing: Timing::default(),
            indicators: None,
            disabled: false,
        }
    }
}

impl Lighting {
    pub fn mode_available(&self) -> bool {
        !self.disabled || self.mode >= EFFECT_BOUNDARY
    }

    pub fn active(&self) -> bool {
        !self.disabled
            && self.mode < EFFECT_BOUNDARY
            && usize::from(self.layer) < crate::geometry::LAYERS
            && self.brightness[0] != 0
    }

    pub fn render_keys<const N: usize>(
        &self,
        animation: &mut Animation<N>,
        now: u32,
        rows: &[u16],
        leds: &KeyLeds<N>,
        mut write: impl FnMut(usize, [u8; 4], u8),
    ) {
        let effect = if self.mode == 4 {
            Effect::Solid(self.solid)
        } else {
            Effect::standard(self.mode, self.layer)
        };
        animation.select(effect, self.timing, now);
        animation.tick(now, |i| {
            let (row, col) = leds.position(i);
            rows[usize::from(row)] & (1 << col) != 0
        });
        for i in 0..N {
            let (_, col) = leds.position(i);
            let colour = animation.colour(i, col.wrapping_mul(leds.wave_step), |layer| {
                let index = usize::from(layer) * leds.stride + i;
                self.colors
                    .get(index)
                    .and_then(|entry| self.palette.as_chunks::<4>().0.get(usize::from(entry)))
                    .copied()
                    .unwrap_or_default()
            });
            write(i, colour, self.brightness[0]);
        }
    }
}

/// Keys occupy the first N LED indices. Strip entries can follow them in each layer.
pub struct KeyLeds<const N: usize> {
    positions: [(u8, u8); N],
    stride: usize,
    wave_step: u8,
}

impl<const N: usize> KeyLeds<N> {
    pub const fn new(board: &keyboards::Keyboard, wave_step: u8) -> Self {
        let mut positions = [(u8::MAX, 0); N];
        let mut i = 0;
        let mut found = 0;
        while i < board.keys.len() {
            let key = &board.keys[i];
            if let Some(index) = key.led {
                let index = index as usize;
                assert!(index < N && positions[index].0 == u8::MAX);
                positions[index] = (key.row, key.column);
                found += 1;
            }
            i += 1;
        }
        assert!(found == N && N <= board.leds as usize);
        Self {
            positions,
            stride: board.leds as usize,
            wave_step,
        }
    }

    pub const fn position(&self, index: usize) -> (u8, u8) {
        self.positions[index]
    }
}
