use crate::lighting::{ColorMap, Direction, Lighting, Timing, Update};

const PALETTE: u32 = 0b111;
const KEYS: u32 = 0x3ff << 3;
const GLOW: u32 = 0x3ff << 13;
pub const BRIGHTNESS: u32 = 1 << 23;
const MODE: u32 = 1 << 24;
const SLEEP: u32 = 1 << 25;
const BLUETOOTH: u32 = 1 << 26;
const ALL: u32 = PALETTE | KEYS | GLOW | BRIGHTNESS | MODE;

#[derive(Default)]
pub struct Display {
    #[cfg(any(feature = "host-model", feature = "wireless"))]
    radio_dirty: u32,
    #[cfg(any(feature = "host-model", feature = "wireless"))]
    radio_sleep: Option<bool>,
    manual: u8,
    hue: u8,
    pub state: Lighting,
    pub dirty: u32,
    pub sleep: Option<bool>,
}

#[cfg(any(feature = "host-model", feature = "wireless"))]
impl Display {
    pub fn radio_sleep_cancelled(&self) -> bool {
        self.radio_sleep == Some(false)
    }

    pub fn radio_dirty(&self) -> u32 {
        self.radio_dirty
    }

    pub fn clear_radio_dirty(&mut self, bits: u32) {
        self.radio_dirty &= !bits;
    }

    pub fn take_radio_dirty(&mut self) -> u32 {
        core::mem::take(&mut self.radio_dirty)
    }

    pub fn take_radio_sleep(&mut self) -> Option<bool> {
        self.radio_sleep.take()
    }
}

impl Display {
    fn mark(&mut self, bits: u32) {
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

    pub fn bluetooth(&mut self, colours: [[u8; 18]; 2]) -> bool {
        if self.state.bluetooth == Some(colours) {
            return false;
        }
        self.state.bluetooth = Some(colours);
        self.mark(if self.state.mode == 0 {
            MODE
        } else {
            BLUETOOTH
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
        self.mark(KEYS | GLOW | MODE);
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

#[derive(Default)]
pub struct Delivery {
    pending: u32,
    refresh_bluetooth: bool,
    retry: bool,
}

impl Delivery {
    pub fn start(&mut self) {
        self.pending = ALL;
        self.refresh_bluetooth = true;
        self.retry = false;
    }

    pub fn retry(&mut self) {
        if !self.retry {
            self.pending |= ALL;
            self.refresh_bluetooth = true;
            self.retry = true;
        }
    }

    pub fn mark(&mut self, dirty: u32) {
        self.pending |= dirty;
    }

    pub fn set_sleep(&mut self, requested: bool) {
        if requested {
            self.pending |= SLEEP;
        } else {
            self.pending &= !SLEEP;
        }
    }

    pub fn brightness(&mut self) {
        self.pending |= BRIGHTNESS;
    }

    pub fn mode(&mut self) {
        self.pending |= MODE;
    }

    pub fn available(&self, allow_mode: bool) -> u32 {
        if !crate::geometry::LIGHTING {
            self.pending & (BRIGHTNESS | SLEEP)
        } else if allow_mode {
            self.pending
        } else {
            self.pending & !MODE
        }
    }

    pub fn next_lighting(&mut self, online: bool, state: &Lighting) -> Option<(Update, bool)> {
        if core::mem::take(&mut self.refresh_bluetooth)
            && state.mode != 0
            && state.bluetooth.is_some()
        {
            self.pending |= BLUETOOTH;
        }
        self.next(online && state.mode_available())
    }

    pub fn next(&self, allow_mode: bool) -> Option<(Update, bool)> {
        self.select(self.available(allow_mode))
    }

    pub fn next_status(&self) -> Option<(Update, bool)> {
        self.select(self.available(true) & (BRIGHTNESS | MODE | SLEEP))
    }

    fn select(&self, pending: u32) -> Option<(Update, bool)> {
        let first = if self.retry && pending & KEYS != 0 {
            pending & KEYS
        } else {
            pending
        };
        let update = match first.trailing_zeros() as u8 {
            i @ 0..=2 => Update::Palette(i),
            i @ 3..=12 => Update::Keys(i - 3),
            i @ 13..=22 => Update::Underglow(i - 13),
            23 => Update::Brightness,
            24 => Update::Mode,
            25 => Update::Sleep,
            26 => Update::Bluetooth,
            _ => return None,
        };
        Some((update, pending & (pending - 1) != 0))
    }

    pub fn sent(&mut self, update: Update) {
        let bit = match update {
            Update::Palette(i) => i,
            Update::Keys(i) => 3 + i,
            Update::Underglow(i) => 13 + i,
            Update::Brightness => 23,
            Update::Mode => 24,
            Update::Sleep => 25,
            Update::Bluetooth => 26,
        };
        self.pending &= !(1 << bit);
        if self.pending & !(MODE | SLEEP) == 0 {
            self.retry = false;
        }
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
    fn status_delivers_power_and_mode_without_consuming_layer_data() {
        let mut queue = Delivery::default();
        queue.start();
        queue.set_sleep(true);
        if !crate::geometry::LIGHTING {
            assert_eq!(queue.next_status(), Some((Update::Brightness, true)));
            queue.sent(Update::Brightness);
            assert_eq!(queue.next_status(), Some((Update::Sleep, false)));
            queue.sent(Update::Sleep);
            assert_eq!(queue.next(true), None);
            return;
        }
        for (expected, more) in [
            (Update::Brightness, true),
            (Update::Mode, true),
            (Update::Sleep, false),
        ] {
            assert_eq!(queue.next_status(), Some((expected, more)));
            queue.sent(expected);
        }
        assert_eq!(queue.next_status(), None);
        queue.mode();
        assert_eq!(queue.next(true), Some((Update::Palette(0), true)));
        assert_eq!(queue.available(true), ALL & !BRIGHTNESS);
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
