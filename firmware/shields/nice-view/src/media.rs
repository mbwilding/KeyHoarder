use super::{HEIGHT, WIDTH};

pub const MEDIA_BYTES: usize = 444;
pub const MAX_FRAMES: usize = 10;
const HEADER: usize = 3 + MAX_FRAMES;
pub const MAX_PIXELS: usize = (MEDIA_BYTES - HEADER) * 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Media(pub(crate) [u8; MEDIA_BYTES]);

impl Media {
    pub const EMPTY: Self = Self([0; MEDIA_BYTES]);

    pub fn new(width: u8, height: u8, ticks: &[u8]) -> Option<Self> {
        if width == 0
            || height == 0
            || width > WIDTH
            || height > HEIGHT
            || ticks.is_empty()
            || ticks.len() > MAX_FRAMES
            || ticks.contains(&0)
            || usize::from(width) * usize::from(height) * ticks.len() > MAX_PIXELS
        {
            return None;
        }
        let mut data = Self::EMPTY;
        data.0[..3].copy_from_slice(&[width, height, ticks.len() as u8]);
        data.0[3..3 + ticks.len()].copy_from_slice(ticks);
        Some(data)
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        let data = Self(bytes.try_into().ok()?);
        if data != Self::EMPTY {
            let n = data.frames();
            Self::new(data.width(), data.height(), data.0.get(3..3 + n)?)?;
        }
        Some(data)
    }

    pub fn budget(bytes: usize) -> usize {
        bytes.min(MEDIA_BYTES).saturating_sub(HEADER) * 8
    }

    pub fn used(&self) -> usize {
        if self.frames() == 0 {
            return 0;
        }
        HEADER
            + (usize::from(self.width()) * usize::from(self.height()) * self.frames()).div_ceil(8)
    }

    pub fn width(&self) -> u8 {
        self.0[0]
    }
    pub fn height(&self) -> u8 {
        self.0[1]
    }
    pub fn frames(&self) -> usize {
        self.0[2].into()
    }

    pub fn set(&mut self, index: usize) {
        if index < MAX_PIXELS {
            self.0[HEADER + index / 8] |= 1 << (index % 8);
        }
    }

    pub fn pixel(&self, index: usize) -> bool {
        index < MAX_PIXELS && self.0[HEADER + index / 8] & (1 << (index % 8)) != 0
    }

    pub fn frame(&self, now_ms: u64) -> u8 {
        if self.frames() < 2 {
            return 0;
        }
        let delays = &self.0[3..3 + self.frames()];
        let total = delays.iter().copied().map(u64::from).sum::<u64>();
        let mut t = (now_ms / 10) % total;
        for (i, &delay) in delays.iter().enumerate() {
            if t < u64::from(delay) {
                return i as u8;
            }
            t -= u64::from(delay);
        }
        0
    }
}
