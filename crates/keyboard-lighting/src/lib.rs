#![no_std]
#![forbid(unsafe_code)]

pub type Rgbw = [u8; 4];

pub const EFFECTS: [&str; 9] = [
    "Layer colors",
    "Rainbow wave",
    "Rainbow",
    "Stalker",
    "Red",
    "Green",
    "Blue",
    "White",
    "Off",
];
pub const OFF: u8 = EFFECTS.len() as u8 - 1;
pub const FRAME_MS: u32 = 16;
pub const SOLIDS: [Rgbw; 5] = [
    [255, 0, 0, 0],
    [0, 255, 0, 0],
    [0, 0, 255, 0],
    [0, 0, 0, 255],
    [0; 4],
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effect {
    #[default]
    Off,
    Layer(u8),
    Solid(Rgbw),
    Rainbow {
        wave: bool,
    },
    Stalker(Rgbw),
}

impl Effect {
    pub fn standard(mode: u8, layer: u8) -> Self {
        match mode {
            0 => Self::Layer(layer),
            1 | 2 => Self::Rainbow { wave: mode == 1 },
            3 => Self::Stalker(SOLIDS[0]),
            4..OFF => Self::Solid(SOLIDS[usize::from(mode - 4)]),
            _ => Self::Off,
        }
    }
}

pub fn scale(colour: Rgbw, level: u8) -> Rgbw {
    colour.map(|v| ((u16::from(v) * u16::from(level) + 127) / 255) as u8)
}

pub fn rgb_pwm([r, g, b, w]: Rgbw, level: u8, max: u8) -> [u8; 3] {
    let gain = u32::from(level) * u32::from(max);
    [r, g, b].map(|c| ((u32::from(c.saturating_add(w)) * gain + 32512) / 65025) as u8)
}

fn rainbow(phase: u8) -> Rgbw {
    let rising = (phase % 85) * 3;
    let falling = 255 - rising;
    match phase / 85 {
        0 => [falling, rising, 0, 0],
        1 => [0, falling, rising, 0],
        _ => [rising, 0, falling, 0],
    }
}

pub struct Animation<const KEYS: usize> {
    effect: Effect,
    trail: [u8; KEYS],
    fade: Option<u32>,
    frame: u32,
}

impl<const KEYS: usize> Default for Animation<KEYS> {
    fn default() -> Self {
        Self {
            effect: Effect::Off,
            trail: [0; KEYS],
            fade: None,
            frame: 0,
        }
    }
}

impl<const KEYS: usize> Animation<KEYS> {
    pub fn effect(&self) -> Effect {
        self.effect
    }

    pub fn needs_frame(&self) -> bool {
        match self.effect {
            Effect::Rainbow { .. } => true,
            Effect::Stalker(_) => self.trail.iter().any(|&level| level != 0),
            _ => self.fade.is_some(),
        }
    }

    pub fn select(&mut self, effect: Effect, fade: bool, now: u32) {
        if !fade {
            self.fade = None;
        }
        if self.effect != effect {
            self.fade = (fade && self.effect != Effect::Off && matches!(effect, Effect::Layer(_)))
                .then_some(now);
            self.trail.fill(0);
            self.frame = now;
            self.effect = effect;
        }
    }

    pub fn tick(&mut self, now: u32, mut pressed: impl FnMut(usize) -> bool) -> bool {
        let elapsed = now.wrapping_sub(self.frame);
        self.frame = now;
        match self.effect {
            Effect::Rainbow { .. } => true,
            Effect::Stalker(_) => {
                let mut changed = false;
                for (i, v) in self.trail.iter_mut().enumerate() {
                    let next = if pressed(i) {
                        255
                    } else {
                        v.saturating_sub(elapsed.min(255) as u8)
                    };
                    changed |= *v != next;
                    *v = next;
                }
                changed
            }
            _ => {
                let Some(start) = self.fade else { return false };
                if now.wrapping_sub(start) >= 200 {
                    self.fade = None;
                }
                true
            }
        }
    }

    pub fn level(&self, brightness: u8) -> u8 {
        match self.fade {
            Some(start) => {
                (u32::from(brightness) * (50 + self.frame.wrapping_sub(start).min(200)) / 250) as u8
            }
            None => brightness,
        }
    }

    pub fn colour(
        &self,
        index: usize,
        wave_offset: u8,
        layer_colour: impl FnOnce(u8) -> Rgbw,
    ) -> Rgbw {
        match self.effect {
            Effect::Off => [0; 4],
            Effect::Layer(layer) => layer_colour(layer),
            Effect::Solid(colour) => colour,
            Effect::Stalker(colour) => scale(colour, self.trail.get(index).copied().unwrap_or(0)),
            Effect::Rainbow { wave } => {
                let phase = (self.frame / FRAME_MS % 255) as u8;
                rainbow(phase.wrapping_add(if wave { wave_offset } else { 0 }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_regular_modes_have_names_and_colours() {
        assert_eq!(OFF, 8);
        for mode in 0..OFF {
            assert_ne!(Effect::standard(mode, 0), Effect::Off);
        }
        for mode in OFF..=u8::MAX {
            assert_eq!(Effect::standard(mode, 0), Effect::Off);
        }
        for mode in 4..OFF {
            assert_eq!(
                Effect::standard(mode, 0),
                Effect::Solid(SOLIDS[usize::from(mode - 4)])
            );
        }
    }

    #[test]
    fn repeated_layer_packets_preserve_fade_across_wrap() {
        let mut a = Animation::<1>::default();
        a.select(Effect::Layer(0), true, u32::MAX - 110);
        assert!(!a.needs_frame());
        assert_eq!(a.level(255), 255);
        a.select(Effect::Layer(1), true, u32::MAX - 99);
        assert!(a.needs_frame());
        assert_eq!(a.level(255), 51);
        a.select(Effect::Layer(1), true, 0);
        assert!(a.tick(0, |_| false));
        assert_eq!(a.level(255), 153);
        assert!(a.tick(100, |_| false));
        assert!(!a.needs_frame());
        assert_eq!(a.level(255), 255);
        assert!(!a.tick(101, |_| false));
    }

    #[test]
    fn trails_only_light_keys_and_reset_on_mode_change() {
        let mut a = Animation::<2>::default();
        let effect = Effect::Stalker([255, 0, 0, 255]);
        a.select(effect, false, 0);
        assert!(!a.needs_frame());
        a.tick(1, |i| i == 1);
        a.tick(128, |_| false);
        assert!(a.needs_frame());
        assert_eq!(a.colour(1, 0, |_| unreachable!()), [128, 0, 0, 128]);
        assert_eq!(a.colour(2, 0, |_| unreachable!()), [0; 4]);
        a.select(Effect::Off, false, 129);
        a.select(effect, false, 130);
        assert_eq!(a.colour(1, 0, |_| unreachable!()), [0; 4]);
        assert!(!a.needs_frame());
        a.tick(131, |_| true);
        a.tick(386, |_| false);
        assert!(!a.needs_frame());
    }

    #[test]
    fn white_is_folded_into_rgb_before_limiting_pwm() {
        assert_eq!(rgb_pwm([240, 10, 0, 50], 255, 255), [255, 60, 50]);
        assert_eq!(rgb_pwm([0, 0, 0, 255], 128, 175), [88; 3]);
    }
}
