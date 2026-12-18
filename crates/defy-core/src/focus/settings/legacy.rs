use super::Settings;

type Rgb = [u8; 3];

pub(super) struct Leds {
    pixels: [Rgb; 141],
    neuron: Rgb,
}

impl Default for Leds {
    fn default() -> Self {
        Self {
            pixels: [[0; 3]; 141],
            neuron: [0; 3],
        }
    }
}

impl Leds {
    // The stock LED_MAP repeats 35..=68 and ends with 0xff, 0, 0.
    fn index(led: usize) -> Option<usize> {
        match led {
            0..=68 => Some(led),
            69..=174 => Some(led - 34),
            176 | 177 => Some(0),
            _ => None,
        }
    }

    pub(super) fn read(&self, led: usize) -> Rgb {
        Self::index(led).map_or([0; 3], |i| self.pixels[i])
    }

    pub(super) fn write(&mut self, led: usize, rgb: Rgb) {
        if led == 176 {
            self.neuron = rgb;
        } else if let Some(i) = Self::index(led) {
            self.pixels[i] = rgb;
        }
    }

    pub(super) fn fill(&mut self, rgb: Rgb) {
        self.pixels.fill(rgb);
        self.neuron = rgb;
    }
}

pub(in crate::focus) struct Theme<'a> {
    leds: &'a Leds,
    pos: usize,
}

impl Iterator for Theme<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        if self.pos == 178 * 3 {
            return None;
        }
        let channel = self.leds.read(self.pos / 3)[self.pos % 3];
        self.pos += 1;
        Some(channel.into())
    }
}

impl Settings {
    pub(in crate::focus) fn theme(&self) -> Theme<'_> {
        Theme {
            leds: &self.leds,
            pos: 0,
        }
    }

    pub(in crate::focus) fn set_theme(&mut self, values: &[u8]) -> bool {
        let (rgb, tail) = values.as_chunks::<3>();
        if !tail.is_empty() || rgb.is_empty() || rgb.len() > 178 {
            return false;
        }
        let n = rgb.len().min(69);
        self.leds.pixels[..n].copy_from_slice(&rgb[..n]);
        if rgb.len() > 69 {
            let end = rgb.len().min(175);
            self.leds.pixels[35..end - 34].copy_from_slice(&rgb[69..end]);
        }
        for (i, &color) in rgb.iter().enumerate().skip(176) {
            self.leds.write(i, color);
        }
        true
    }

    pub(in crate::focus) fn clear_theme(&mut self) {
        self.leds.fill([0; 3]);
    }

    pub(in crate::focus) fn refresh_theme(&mut self, layer: u8) {
        if self.leds_disabled && self.mode < crate::lighting::EFFECT_BOUNDARY {
            return;
        }
        self.clear_theme();
        self.theme_layer(layer);
    }

    pub(in crate::focus) fn theme_layer(&mut self, layer: u8) {
        if self.leds_disabled || self.mode != 0 {
            return;
        }
        let row = if layer < 10 { usize::from(layer) } else { 0 };
        for pos in [176, 177] {
            let index = usize::from(self.colors[row * 178 + pos]);
            let [r, g, b, _] = self.palette.as_chunks::<4>().0[index];
            self.leds.write(pos, [r, g, b]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_prefix_matches_ordered_individual_writes() {
        let pattern: [Rgb; 178] = core::array::from_fn(|i| [i as u8, 255 - i as u8, 23]);
        let mut settings = Settings::default();
        let mut individual = Leds::default();
        individual.fill([19; 3]);
        for (i, &rgb) in pattern.iter().enumerate() {
            individual.write(i, rgb);
            settings.leds.fill([19; 3]);
            assert!(settings.set_theme(pattern[..=i].as_flattened()));
            assert_eq!(settings.leds.neuron, individual.neuron);
            let mut theme = settings.theme();
            for index in 0..178 {
                let expected = individual.read(index);
                assert_eq!(settings.leds.read(index), expected);
                for channel in expected {
                    assert_eq!(theme.next(), Some(channel.into()));
                }
            }
            assert_eq!(theme.next(), None);
        }
    }

    #[test]
    fn layer_updates_only_write_the_neuron_and_zero_alias() {
        let mut settings = Settings::default();
        settings.leds.fill([77; 3]);
        settings.palette[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        settings.colors[178 + 176] = 1;
        settings.colors[177] = 1;
        settings.theme_layer(1);
        assert_eq!(settings.leds.neuron, [5, 6, 7]);
        for i in [0, 176, 177] {
            assert_eq!(settings.leds.read(i), [1, 2, 3]);
        }
        assert_eq!(settings.leds.read(1), [77; 3]);
        settings.refresh_theme(10);
        assert_eq!(settings.leds.neuron, [1, 2, 3]);
        assert_eq!(settings.leds.read(0), [5, 6, 7]);
        assert_eq!(settings.leds.read(1), [0; 3]);
        settings.mode = 1;
        settings.refresh_theme(1);
        assert_eq!(settings.leds.neuron, [0; 3]);
        assert!(settings.theme().all(|value| value == 0));
    }
}
