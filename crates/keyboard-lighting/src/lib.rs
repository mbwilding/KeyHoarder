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

pub fn step(mode: u8, next: bool, animations: bool) -> u8 {
    let candidate = match (next, mode) {
        (true, m) if m >= OFF - 1 => 0,
        (true, _) => mode + 1,
        (false, 0) => OFF,
        (false, _) => mode - 1,
    };
    if !animations && matches!(candidate, 1..=3) {
        if next { 4 } else { 0 }
    } else {
        candidate
    }
}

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

#[cfg(has_animations)]
fn rainbow(phase: u8) -> Rgbw {
    let rising = (phase % 85) * 3;
    let falling = 255 - rising;
    match phase / 85 {
        0 => [falling, rising, 0, 0],
        1 => [0, falling, rising, 0],
        _ => [rising, 0, falling, 0],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub fade_ms: u16,
    pub speed_percent: u8,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            fade_ms: 0,
            speed_percent: 100,
        }
    }
}

#[cfg(has_animations)]
const PHASE: u32 = FRAME_MS * 100;
#[cfg(has_animations)]
const CYCLE: u32 = PHASE * 255;

#[cfg(has_animations)]
struct LayerFade {
    from: u8,
    elapsed_ms: u16,
    weight: u16,
}

#[cfg(has_animations)]
impl LayerFade {
    fn start(previous: Option<&Self>, from: u8, to: u8, duration: u16) -> Option<Self> {
        if duration == 0 {
            return None;
        }
        if let Some(fade) = previous
            && fade.from == to
        {
            return (fade.weight != 0).then(|| Self {
                from,
                elapsed_ms: duration.saturating_sub(fade.elapsed_ms),
                weight: 256 - fade.weight,
            });
        }
        // A third layer starts from whichever layer is contributing more colour.
        let from = previous.filter(|f| f.weight < 128).map_or(from, |f| f.from);
        Some(Self {
            from,
            elapsed_ms: 0,
            weight: 0,
        })
    }

    fn blend(&self, from: Rgbw, to: Rgbw) -> Rgbw {
        let w = self.weight;
        core::array::from_fn(|i| {
            ((u16::from(from[i]) * (256 - w) + u16::from(to[i]) * w + 128) >> 8) as u8
        })
    }
}

#[cfg(has_animations)]
pub struct Animation<const KEYS: usize> {
    timing: Timing,
    progress: u32,
    effect: Effect,
    trail: [u8; KEYS],
    fade: Option<LayerFade>,
    frame: u32,
}

#[cfg(has_animations)]
impl<const KEYS: usize> Default for Animation<KEYS> {
    fn default() -> Self {
        Self {
            timing: Timing::default(),
            progress: 0,
            effect: Effect::Off,
            trail: [0; KEYS],
            fade: None,
            frame: 0,
        }
    }
}

#[cfg(has_animations)]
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

    pub fn select(&mut self, effect: Effect, timing: Timing, now: u32) {
        self.timing = timing;
        if self.effect != effect {
            self.fade = match (self.effect, effect) {
                (Effect::Layer(from), Effect::Layer(to)) => {
                    LayerFade::start(self.fade.as_ref(), from, to, timing.fade_ms)
                }
                _ => None,
            };
            self.trail.fill(0);
            self.progress = if matches!(effect, Effect::Rainbow { .. }) {
                (now % CYCLE * u32::from(timing.speed_percent)) % CYCLE
            } else {
                0
            };
            self.frame = now;
            self.effect = effect;
        } else if timing.fade_ms == 0 {
            self.fade = None;
        }
    }

    pub fn tick(&mut self, now: u32, mut pressed: impl FnMut(usize) -> bool) -> bool {
        let elapsed = now.wrapping_sub(self.frame);
        self.frame = now;
        match self.effect {
            Effect::Rainbow { .. } => {
                self.progress = (self.progress
                    + elapsed % CYCLE * u32::from(self.timing.speed_percent))
                    % CYCLE;
                true
            }
            Effect::Stalker(_) => {
                let elapsed =
                    self.progress + elapsed.min(25500) * u32::from(self.timing.speed_percent);
                self.progress = elapsed % 100;
                let decay = (elapsed / 100).min(255) as u8;
                let mut changed = false;
                for (i, v) in self.trail.iter_mut().enumerate() {
                    let next = if pressed(i) {
                        255
                    } else {
                        v.saturating_sub(decay)
                    };
                    changed |= *v != next;
                    *v = next;
                }
                changed
            }
            _ => {
                let Some(fade) = &mut self.fade else {
                    return false;
                };
                let elapsed = u32::from(fade.elapsed_ms).saturating_add(elapsed);
                let duration = u32::from(self.timing.fade_ms);
                if elapsed >= duration {
                    self.fade = None;
                } else {
                    fade.elapsed_ms = elapsed as u16;
                    fade.weight = ((elapsed << 8) / duration) as u16;
                }
                true
            }
        }
    }

    pub fn colour(&self, index: usize, wave_offset: u8, layer_colour: impl Fn(u8) -> Rgbw) -> Rgbw {
        match self.effect {
            Effect::Off => [0; 4],
            Effect::Layer(layer) => {
                let to = layer_colour(layer);
                match &self.fade {
                    Some(fade) => fade.blend(layer_colour(fade.from), to),
                    None => to,
                }
            }
            Effect::Solid(colour) => colour,
            Effect::Stalker(colour) => scale(colour, self.trail.get(index).copied().unwrap_or(0)),
            Effect::Rainbow { wave } => {
                let offset = if wave { u32::from(wave_offset) } else { 0 };
                rainbow(((self.progress / PHASE + offset) % 255) as u8)
            }
        }
    }
}

#[cfg(not(has_animations))]
#[derive(Default)]
pub struct Animation<const KEYS: usize>(Effect);

#[cfg(not(has_animations))]
impl<const KEYS: usize> Animation<KEYS> {
    pub fn effect(&self) -> Effect {
        self.0
    }
    pub fn needs_frame(&self) -> bool {
        false
    }
    pub fn select(&mut self, effect: Effect, _: Timing, _: u32) {
        self.0 = match effect {
            Effect::Rainbow { .. } | Effect::Stalker(_) => Effect::Off,
            _ => effect,
        };
    }
    pub fn tick(&mut self, _: u32, _: impl FnMut(usize) -> bool) -> bool {
        false
    }
    pub fn colour(&self, _: usize, _: u8, layer_colour: impl Fn(u8) -> Rgbw) -> Rgbw {
        match self.0 {
            Effect::Layer(layer) => layer_colour(layer),
            Effect::Solid(colour) => colour,
            _ => [0; 4],
        }
    }
}

#[cfg(test)]
#[test]
fn static_effects_skip_animations_in_both_directions() {
    assert_eq!(step(0, true, false), 4);
    assert_eq!(step(4, false, false), 0);
    assert_eq!(step(0, true, true), 1);
    assert_eq!(step(4, false, true), 3);
}

#[cfg(all(test, not(has_animations)))]
#[test]
fn static_lighting_uses_no_trail_or_frame_timer() {
    assert_eq!(size_of::<Animation<80>>(), size_of::<Effect>());
    let mut lights = Animation::<80>::default();
    lights.select(Effect::Layer(1), Timing::default(), 0);
    lights.select(
        Effect::Layer(2),
        Timing {
            fade_ms: 200,
            ..Timing::default()
        },
        1,
    );
    assert_eq!(lights.colour(1, 0, |layer| [layer; 4]), [2; 4]);
    assert!(!lights.tick(100, |_| panic!()));
    assert!(!lights.needs_frame());
}

#[cfg(all(test, has_animations))]
mod tests {
    use super::*;

    #[test]
    fn rainbow_wave_is_continuous_for_every_offset() {
        for offset in 0..=u8::MAX {
            let mut animation = Animation::<0>::default();
            animation.select(Effect::Rainbow { wave: true }, Timing::default(), 0);
            let colour = |a: &Animation<0>| a.colour(0, offset, |_| unreachable!());
            animation.tick(0, |_| false);
            let first = colour(&animation);
            let mut previous = first;
            for frame in 1..=255 {
                animation.tick(frame * FRAME_MS, |_| false);
                let next = colour(&animation);
                assert!(
                    previous.iter().zip(next).all(|(a, b)| a.abs_diff(b) <= 3),
                    "offset {offset} frame {frame}: {previous:?} to {next:?}"
                );
                previous = next;
            }
            assert_eq!(previous, first);
        }
    }

    #[test]
    fn layer_fade_blends_each_channel_and_preserves_unchanged_leds() {
        let mut a = Animation::<2>::default();
        let timing = Timing {
            fade_ms: 400,
            ..Timing::default()
        };
        let colours = [[255, 0, 77, 10], [0, 255, 77, 110]];
        let key = |a: &Animation<2>| a.colour(0, 0, |i| colours[usize::from(i)]);
        a.select(Effect::Layer(0), timing, 0);
        assert!(!a.needs_frame());
        a.select(Effect::Layer(1), timing, 20);
        assert_eq!(key(&a), colours[0]);
        for (now, expected) in [
            (120, [191, 64, 77, 35]),
            (220, [128, 128, 77, 60]),
            (320, [64, 191, 77, 85]),
            (420, colours[1]),
        ] {
            assert!(a.tick(now, |_| false));
            assert_eq!(key(&a), expected);
            assert_eq!(a.colour(1, 0, |_| [255; 4]), [255; 4]);
        }
        assert!(!a.needs_frame());
        a.select(Effect::Layer(0), Timing::default(), 421);
        assert_eq!(key(&a), colours[0]);
        assert!(!a.needs_frame());
    }

    #[test]
    fn releasing_a_layer_reverses_the_fade_from_the_displayed_colour() {
        let mut a = Animation::<1>::default();
        let timing = Timing {
            fade_ms: 200,
            ..Timing::default()
        };
        let key = |a: &Animation<1>| a.colour(0, 0, |i| [i * 200; 4]);
        a.select(Effect::Layer(0), timing, 0);
        a.select(Effect::Layer(1), timing, 0);
        a.tick(50, |_| false);
        assert_eq!(key(&a), [50; 4]);
        a.select(Effect::Layer(0), timing, 50);
        assert_eq!(key(&a), [50; 4]);
        a.tick(75, |_| false);
        assert_eq!(key(&a), [25; 4]);
        a.tick(100, |_| false);
        assert_eq!(key(&a), [0; 4]);
        assert!(!a.needs_frame());
        a.select(Effect::Layer(1), timing, 120);
        a.tick(140, |_| false);
        a.select(Effect::Layer(1), Timing::default(), 140);
        assert_eq!(key(&a), [200; 4]);
        assert!(!a.needs_frame());
    }

    #[test]
    fn a_fast_layer_chord_skips_the_intermediate_colour() {
        let mut a = Animation::<1>::default();
        let timing = Timing {
            fade_ms: 200,
            ..Timing::default()
        };
        let key = |a: &Animation<1>| a.colour(0, 0, |i| SOLIDS[usize::from(i)]);
        a.select(Effect::Layer(0), timing, 0);
        a.select(Effect::Layer(1), timing, 1);
        a.select(Effect::Layer(0), timing, 2);
        assert!(!a.needs_frame());
        a.select(Effect::Layer(1), timing, 3);
        a.select(Effect::Layer(2), timing, 4);
        assert_eq!(key(&a), [255, 0, 0, 0]);
        a.tick(104, |_| false);
        assert_eq!(key(&a), [128, 0, 128, 0]);
        a.tick(204, |_| false);
        assert_eq!(key(&a), [0, 0, 255, 0]);
    }

    #[test]
    fn timing_controls_rainbows_and_trails() {
        let mut a = Animation::<1>::default();
        let mut timing = Timing {
            speed_percent: 50,
            ..Timing::default()
        };
        let effect = Effect::Rainbow { wave: false };
        let colour = |anim: &Animation<1>| anim.colour(0, 0, |_| unreachable!());
        a.select(effect, timing, 0);
        a.tick(2 * FRAME_MS, |_| false);
        assert_eq!(colour(&a), rainbow(1));
        timing.speed_percent = 200;
        a.select(effect, timing, 2 * FRAME_MS);
        assert_eq!(colour(&a), rainbow(1));
        a.tick(3 * FRAME_MS, |_| false);
        assert_eq!(colour(&a), rainbow(3));

        for speed_percent in [25, 50, 100, 200] {
            let mut trail = Animation::<1>::default();
            trail.select(
                Effect::Stalker([255; 4]),
                Timing {
                    speed_percent,
                    ..timing
                },
                0,
            );
            trail.tick(0, |_| true);
            for ms in 1..=100 {
                trail.tick(ms, |_| false);
            }
            assert_eq!(colour(&trail), [255 - speed_percent; 4]);
        }
    }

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
        let key = |a: &Animation<1>| a.colour(0, 0, |i| [255 * i; 4]);
        let timing = Timing {
            fade_ms: 200,
            ..Timing::default()
        };
        a.select(Effect::Layer(0), timing, u32::MAX - 110);
        assert!(!a.needs_frame());
        assert_eq!(key(&a), [0; 4]);
        a.select(Effect::Layer(1), timing, u32::MAX - 99);
        assert!(a.needs_frame());
        assert_eq!(key(&a), [0; 4]);
        a.select(Effect::Layer(1), timing, 0);
        assert!(a.tick(0, |_| false));
        assert_eq!(key(&a), [128; 4]);
        assert!(a.tick(100, |_| false));
        assert!(!a.needs_frame());
        assert_eq!(key(&a), [255; 4]);
        assert!(!a.tick(101, |_| false));
    }

    #[test]
    fn trails_only_light_keys_and_reset_on_mode_change() {
        let mut a = Animation::<2>::default();
        let effect = Effect::Stalker([255, 0, 0, 255]);
        a.select(effect, Timing::default(), 0);
        assert!(!a.needs_frame());
        a.tick(1, |i| i == 1);
        a.tick(128, |_| false);
        assert!(a.needs_frame());
        assert_eq!(a.colour(1, 0, |_| unreachable!()), [128, 0, 0, 128]);
        assert_eq!(a.colour(2, 0, |_| unreachable!()), [0; 4]);
        a.select(Effect::Off, Timing::default(), 129);
        a.select(effect, Timing::default(), 130);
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
