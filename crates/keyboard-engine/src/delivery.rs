use crate::lighting::{Direction, Lighting, Update};

const PALETTE: u32 = 0b111;
const KEYS: u32 = 0x3ff << 3;
const GLOW: u32 = 0x3ff << 13;
pub const BRIGHTNESS: u32 = 1 << 23;
const MODE: u32 = 1 << 24;
const SLEEP: u32 = 1 << 25;
const ALL: u32 = PALETTE | KEYS | GLOW | BRIGHTNESS | MODE;

#[derive(Default)]
pub struct Display {
    #[cfg(any(feature = "host-model", feature = "wireless"))]
    radio_dirty: u32,
    #[cfg(any(feature = "host-model", feature = "wireless"))]
    radio_sleep: Option<bool>,
    pub state: Lighting,
    pub dirty: u32,
    pub sleep: Option<bool>,
    pub effect_refresh: bool,
    pub layer_refresh: bool,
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

    pub fn set_enabled(&mut self, enabled: bool) {
        self.state.disabled = !enabled;
        self.effect_refresh = true;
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
        self.effect_refresh = true;
        self.state.mode = direction.select(self.state.mode);
        self.mark(MODE);
    }

    pub fn layer_changed(&mut self) {
        self.layer_refresh = true;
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

    pub fn set_palette(&mut self, palette: &[u8; 64]) {
        self.state.palette.copy_from_slice(palette);
        self.mark(PALETTE | MODE);
    }

    pub fn set_colors(&mut self, colors: &[u8; 1780]) {
        self.state.colors.copy_from_slice(colors);
        self.mark(KEYS | GLOW | MODE);
    }

    pub fn set_brightness(&mut self, wired: [u8; 2], wireless: [u8; 2]) {
        self.state.brightness = wired;
        self.state.wireless = wireless;
        self.dirty |= BRIGHTNESS;
    }

    pub fn set_mode(&mut self, mode: u8, fade: bool) {
        self.state.mode = mode;
        self.state.fade = fade;
        self.mark(MODE);
    }
}

#[derive(Default)]
pub struct Delivery {
    pending: u32,
    retry: bool,
}

impl Delivery {
    pub fn start(&mut self) {
        self.pending = ALL;
        self.retry = false;
    }

    pub fn retry(&mut self) {
        if !self.retry {
            self.pending |= ALL;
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
        if allow_mode {
            self.pending
        } else {
            self.pending & !MODE
        }
    }

    pub fn next(&self, allow_mode: bool) -> Option<(Update, bool)> {
        let pending = self.available(allow_mode);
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
    fn repeated_layer_notification_refreshes_only_the_layer_effect() {
        let mut display = Display::default();
        display.layer_changed();
        assert_eq!(display.dirty, MODE);
        display.set_mode(1, false);
        display.dirty = 0;
        display.layer_changed();
        assert_eq!(display.dirty, 0);
    }
}
