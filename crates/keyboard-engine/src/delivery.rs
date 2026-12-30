use crate::lighting::{ColorMap, Direction, Indicators, Lighting, Timing};

pub const PALETTE: u8 = 1;
pub const COLORS: u8 = 2;
pub const BRIGHTNESS: u8 = 4;
pub const MODE: u8 = 8;
pub const INDICATORS: u8 = 16;
pub const LAYER_INDICATORS: u8 = 32;

#[derive(Default)]
pub struct Display {
    #[cfg(any(feature = "host-model", feature = "wireless"))]
    radio_dirty: u8,
    #[cfg(any(feature = "host-model", feature = "wireless"))]
    radio_sleep: Option<bool>,
    manual: u8,
    hue: u8,
    pub state: Lighting,
    pub dirty: u8,
    pub sleep: Option<bool>,
}

#[cfg(any(feature = "host-model", feature = "wireless"))]
impl Display {
    pub fn radio_sleep_cancelled(&self) -> bool {
        self.radio_sleep == Some(false)
    }

    pub fn radio_dirty(&self) -> u8 {
        self.radio_dirty
    }

    pub fn clear_radio_dirty(&mut self, bits: u8) {
        self.radio_dirty &= !bits;
    }

    pub fn take_radio_dirty(&mut self) -> u8 {
        core::mem::take(&mut self.radio_dirty)
    }

    pub fn take_radio_sleep(&mut self) -> Option<bool> {
        self.radio_sleep.take()
    }
}

impl Display {
    fn mark(&mut self, bits: u8) {
        self.dirty |= bits;
        #[cfg(any(feature = "host-model", feature = "wireless"))]
        {
            self.radio_dirty |= bits;
        }
    }
    pub fn mode(&self) -> u8 {
        self.state.mode
    }

    pub fn disabled(&self) -> bool {
        self.state.disabled
    }

    pub fn set_indicators(&mut self, colours: Indicators) -> bool {
        if self.state.indicators == Some(colours) {
            return false;
        }
        self.state.indicators = Some(colours);
        self.mark(if self.mode() == 0 {
            LAYER_INDICATORS
        } else {
            INDICATORS
        });
        true
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.state.disabled = !enabled;
        self.mark(BRIGHTNESS);
        if enabled {
            self.mark(MODE);
        }
    }

    pub fn set_sleep(&mut self, requested: bool) {
        self.sleep = Some(requested);
        #[cfg(any(feature = "host-model", feature = "wireless"))]
        {
            self.radio_sleep = Some(requested);
        }
    }

    pub fn step_effect(&mut self, direction: Direction) {
        self.state.mode = direction.select(self.state.mode);
        self.state.solid = crate::lighting::SOLIDS[0];
        self.hue = 0;
        self.mark(MODE);
    }

    pub fn control(&mut self, code: u16) {
        use hid_reports::names::{
            HUE_DOWN, HUE_UP, LAYER_BLUE, LAYER_COLORS, LAYER_RED, LED_BRIGHT, LED_DIM, SOLID_COLOR,
        };
        let state = &mut self.state;
        match code {
            LED_DIM | LED_BRIGHT => {
                for level in state.brightness.iter_mut().chain(&mut state.wireless) {
                    *level = if code == LED_DIM {
                        level.saturating_sub(17)
                    } else {
                        level.saturating_add(17)
                    };
                }
                self.mark(BRIGHTNESS);
                return;
            }
            LAYER_COLORS if state.mode != 0 => {
                self.manual = state.mode;
                state.mode = 0;
            }
            LAYER_COLORS => {
                state.mode = if self.manual == 0 || self.manual >= keyboard_lighting::OFF {
                    Direction::Next.select(0)
                } else {
                    self.manual
                };
            }
            LAYER_RED..=LAYER_BLUE => {
                let i = usize::from(code - LAYER_RED);
                const PRESETS: [[u8; 3]; 3] = keyboards::BOARD.presets;
                let [r, g, b] = PRESETS[i];
                self.hue = i as u8 * 85;
                state.solid = [r, g, b, 0];
                state.mode = 4;
            }
            SOLID_COLOR => state.mode = 4,
            HUE_DOWN | HUE_UP => {
                self.hue = self.hue.wrapping_add(if code == HUE_UP { 8 } else { 248 });
                state.solid = keyboard_lighting::rainbow(self.hue);
                state.mode = 4;
            }
            _ => return,
        }
        self.mark(MODE);
    }

    pub fn layer_changed(&mut self) {
        if self.state.mode == 0 {
            self.mark(MODE);
        }
    }

    pub fn set_layer(&mut self, layer: u8) {
        if self.state.layer != layer {
            self.state.layer = layer;
            self.layer_changed();
        }
    }

    pub fn set_palette(&mut self, palette: &[u8; crate::geometry::PALETTE_BYTES]) {
        self.state.palette.copy_from_slice(palette);
        self.mark(PALETTE | MODE);
    }

    pub fn set_colors(&mut self, colors: &ColorMap) {
        self.state.colors.clone_from(colors);
        self.mark(COLORS | MODE);
    }

    pub fn set_brightness(&mut self, wired: [u8; 2], wireless: [u8; 2]) {
        self.state.brightness = wired;
        self.state.wireless = wireless;
        self.mark(BRIGHTNESS);
    }

    pub fn set_mode(&mut self, mode: u8, timing: Timing) {
        self.state.mode = mode;
        self.hue = 0;
        self.state.solid = crate::lighting::SOLIDS[0];
        self.state.timing = timing;
        self.mark(MODE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_controls_preserve_the_layer_palette_and_return_to_the_last_effect() {
        use hid_reports::names::*;
        let mut d = Display::default();
        let palette = d.state.palette;
        d.control(LAYER_COLORS);
        assert_eq!(d.mode(), Direction::Next.select(0));
        d.control(LED_DIM);
        assert_eq!(d.state.brightness, [238; 2]);
        assert_eq!(d.state.wireless, [111; 2]);
        d.control(LED_BRIGHT);
        assert_eq!(d.state.brightness, [255; 2]);
        for (i, key) in [LAYER_RED, LAYER_GREEN, LAYER_BLUE].into_iter().enumerate() {
            d.control(key);
            assert_eq!(d.state.solid[..3], keyboards::BOARD.presets[i]);
            d.control(LAYER_COLORS);
            assert_eq!(d.mode(), 0);
            d.control(LAYER_COLORS);
            assert_eq!(d.mode(), 4);
            assert_eq!(d.state.solid[..3], keyboards::BOARD.presets[i]);
        }
        d.control(HUE_UP);
        let colour = d.state.solid;
        d.control(HUE_DOWN);
        assert_ne!(d.state.solid, colour);
        d.control(SOLID_COLOR);
        assert_eq!(d.mode(), 4);
        assert_eq!(d.state.palette, palette);
    }

    #[test]
    fn repeated_layer_notification_refreshes_only_the_layer_effect() {
        let mut display = Display::default();
        display.layer_changed();
        assert_eq!(display.dirty, MODE);
        display.set_mode(1, Timing::default());
        display.dirty = 0;
        display.layer_changed();
        assert_eq!(display.dirty, 0);
    }
}
