use super::*;

mod record;
pub use record::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, MAX_RECORD};

pub type LayerNames = [[u8; LAYER_NAME_BYTES]; LAYER_NAMES_COUNT];

pub struct Model {
    #[cfg(feature = "screens")]
    pub screens: Option<Screens>,
    pub(crate) settings: Settings,
    pub(crate) tables: Tables,
    pub(crate) lighting: LightingEdits,
    pub(crate) custom: [u16; keyboard_engine::geometry::KEYS],
    pub(crate) transparency: Transparency,
    pub(crate) default_layer: u16,
    pub(crate) chord_dirty: bool,
    pub(crate) entry_map_dirty: bool,
    pub(crate) entry_end: usize,
    pub(crate) pending_entry_end: usize,
    pub(crate) aliases: Aliases,
    pub(crate) remap_remaining: Option<Remap>,
    pub(crate) tap_hold_dirty: bool,
    pub(crate) pointer_dirty: bool,
    pub(crate) idle_dirty: bool,
    pub(crate) shift_dirty: bool,
    pub(crate) macro_dirty: bool,
    pub(crate) keymap_dirty: bool,
    pub(crate) keyscan: u8,
    pub(crate) keyscan_pending: bool,
    pub(crate) alias_rewrites: bool,
    pub(crate) layer_names: LayerNames,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub const fn new() -> Self {
        let mut layer_names = [[0; LAYER_NAME_BYTES]; LAYER_NAMES_COUNT];
        let layers = keyboards::BOARD.layers;
        let mut i = 0;
        while i < layers.len() {
            let name = layers[i].name.as_bytes();
            layer_names[i]
                .split_at_mut(name.len())
                .0
                .copy_from_slice(name);
            i += 1;
        }
        Self {
            #[cfg(feature = "screens")]
            screens: None,
            settings: Settings::DEFAULT,
            tables: Tables::new(),
            lighting: LightingEdits::new(),
            custom: keyboard_engine::layout::default_keys(),
            transparency: Transparency::FACTORY,
            default_layer: 0,
            chord_dirty: false,
            entry_map_dirty: false,
            entry_end: 0,
            pending_entry_end: 0,
            aliases: Aliases::new(),
            remap_remaining: None,
            tap_hold_dirty: false,
            pointer_dirty: false,
            idle_dirty: false,
            shift_dirty: false,
            macro_dirty: !keyboards::BOARD.macros.is_empty(),
            keymap_dirty: false,
            keyscan: 15,
            keyscan_pending: false,
            alias_rewrites: false,
            layer_names,
        }
    }

    #[cfg(feature = "screens")]
    pub fn set_screen(&mut self, right: bool, data: &[u8]) -> Result<(), Rejected> {
        let screens = self.screens.as_mut().ok_or(Rejected)?;
        let mut layout = ScreenLayout::decode(data, right).ok_or(Rejected)?;
        layout.upgrade();
        screens.layouts[usize::from(right)] = layout;
        Ok(())
    }

    pub fn layer_names(&self) -> &LayerNames {
        &self.layer_names
    }

    pub fn default_layer(&self) -> u16 {
        self.default_layer
    }

    pub fn set_default_layer(&mut self, layer: u16) {
        self.default_layer = layer;
        self.keymap_dirty = true;
    }

    pub fn keyscan(&self) -> u8 {
        self.keyscan
    }

    pub fn set_keyscan(&mut self, interval: u8) {
        self.keyscan = interval;
        self.keyscan_pending = true;
    }

    pub fn take_keyscan_interval(&mut self) -> Option<u8> {
        core::mem::take(&mut self.keyscan_pending).then_some(self.keyscan)
    }

    pub fn apply_lighting(&mut self, display: &mut Display) {
        let edits = core::mem::take(&mut self.lighting);
        if edits.palette {
            display.set_palette(&self.tables.palette);
        }
        if edits.colors {
            display.set_colors(&self.tables.colors);
        }
        if edits.brightness {
            let [wired, wireless] = self.settings.brightness();
            display.set_brightness(wired, wireless);
        }
        #[cfg(settings_lighting)]
        if edits.mode {
            #[cfg(settings_animations)]
            let timing = lighting::Timing {
                speed_percent: self.settings.lighting.animation_speed_percent,
            };
            #[cfg(not(settings_animations))]
            let timing = lighting::Timing::default();
            display.set_mode(self.tables.mode, timing);
        }
    }

    pub fn apply_macro_map(
        &mut self,
        keyboard: &mut Keyboard,
        mut emit: impl FnMut(Output),
    ) -> bool {
        if !core::mem::take(&mut self.macro_dirty) {
            return false;
        }
        keyboard.replace_macros(&self.tables.macros, &mut emit);
        true
    }

    /// Apply changed settings to the engine, except the keymap.
    pub fn apply_settings(&mut self, keyboard: &mut Keyboard, emit: &mut impl FnMut(Output)) {
        while self.remap_step() {}
        let settings = &self.settings;
        #[cfg(settings_chords)]
        if core::mem::take(&mut self.chord_dirty) {
            keyboard.chords.configure(
                &self.tables.chords,
                settings.chords.window_ms,
                settings.chords.idle_ms,
            );
        }
        if core::mem::take(&mut self.entry_map_dirty) {
            keyboard
                .entries
                .install_map(&self.tables.multi_actions, &self.aliases);
        }
        #[cfg(settings_multi)]
        if core::mem::take(&mut self.tap_hold_dirty) {
            keyboard.entries.timing = settings.tap_hold;
        }
        #[cfg(settings_mouse)]
        if core::mem::take(&mut self.pointer_dirty) {
            keyboard.pointer.configure(settings.mouse);
        }
        if core::mem::take(&mut self.idle_dirty) {
            #[cfg(settings_lighting)]
            let wired = settings.lighting.wired.idle_timeout_s;
            #[cfg(not(settings_lighting))]
            let wired = 0;
            #[cfg(settings_wireless_lighting)]
            let wireless = settings.lighting.wireless.idle_timeout_s;
            #[cfg(not(settings_wireless_lighting))]
            let wireless = 0;
            #[cfg(settings_battery)]
            let sleep = settings
                .power
                .sleep_enabled
                .then_some(settings.power.sleep_delay_s);
            #[cfg(not(settings_battery))]
            let sleep = None;
            keyboard.idle.configure(wired, wireless, sleep);
        }
        if core::mem::take(&mut self.shift_dirty) {
            keyboard.shift.configure(
                settings.auto_shift,
                #[cfg(settings_caps_word)]
                settings.caps_word,
            );
        }
        self.apply_macro_map(keyboard, &mut *emit);
    }

    pub fn apply_keymap(&mut self, keyboard: &mut Keyboard) {
        if core::mem::take(&mut self.keymap_dirty) {
            keyboard.install_keymap(&self.custom, self.transparency);
        }
    }

    /// Restore old aliases and re-encode a bounded slice before publishing the map.
    #[inline(never)]
    pub fn remap_step(&mut self) -> bool {
        let end = match &mut self.remap_remaining {
            None => return false,
            Some(Remap::Keys(end)) => *end,
            Some(Remap::Aliases(cursor)) => {
                if self
                    .aliases
                    .rebuild_step(&self.tables.multi_actions, cursor)
                {
                    return true;
                }
                self.remap_remaining = None;
                return false;
            }
        };
        let start = end.saturating_sub(8);
        for code in &mut self.custom[start..end] {
            let binding = self.aliases.read(*code);
            self.alias_rewrites |= binding != *code;
            let next = aliases::store(binding, &self.tables.multi_actions);
            self.keymap_dirty |= next != *code;
            *code = next;
        }
        if start == 0 {
            let mut cursor = aliases::Rebuild::default();
            if !self
                .aliases
                .rebuild_step(&self.tables.multi_actions, &mut cursor)
            {
                self.remap_remaining = None;
                return false;
            }
            self.remap_remaining = Some(Remap::Aliases(cursor));
        } else {
            self.remap_remaining = Some(Remap::Keys(start));
        }
        true
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn set(&mut self, field: Field, value: u16) -> Result<(), Rejected> {
        use Field::*;
        field.set(&mut self.settings, value)?;
        match field {
            ChordWindow | ChordIdle => self.chord_dirty = true,
            CapsWordEnabled | CapsWordIdleTimeout | ContinueOnDigits | ContinueOnBackspace
            | AutoShiftEnabled | AutoShiftHold => self.shift_dirty = true,
            HoldTime | DoubleTapWindow | Overlap | MinimumHold | TypingProtection => {
                self.tap_hold_dirty = true
            }
            MouseSpeed
            | MouseRepeat
            | MouseAcceleration
            | MouseAccelerationInterval
            | ScrollSpeed
            | ScrollRepeat
            | MouseMaxSpeed => self.pointer_dirty = true,
            WiredKeys | WiredUnderglow | WirelessKeys | WirelessUnderglow => {
                self.lighting.brightness = true
            }
            AnimationSpeed => self.lighting.mode = true,
            SleepEnabled | SleepDelay | WiredIdle | WirelessIdle => self.idle_dirty = true,
            BatterySaving | TransmitPower | ChannelHop | BluetoothColours => {}
        }
        Ok(())
    }

    pub const fn scalar_count() -> usize {
        SCHEMA.fields().len()
    }

    pub fn scalar_info(index: usize) -> Option<(&'static str, u16, u16)> {
        const INFO: [(&str, u16, u16); Model::scalar_count()] = {
            let mut entries = [("", 0, 0); Model::scalar_count()];
            let mut i = 0;
            while i < entries.len() {
                let field = SCHEMA.fields()[i];
                let (min, max) = field.range();
                entries[i] = (field.name(), min, max);
                i += 1;
            }
            entries
        };
        INFO.get(index).copied()
    }

    pub fn scalar(&self, index: usize) -> Option<u16> {
        Some(SCHEMA.field(index)?.get(&self.settings))
    }

    pub fn set_scalar(&mut self, index: usize, value: u16) -> Result<(), Rejected> {
        self.set(SCHEMA.field(index).ok_or(Rejected)?, value)
    }

    /// Write keys from `offset`, in raw key codes. Writing from zero in order matches a
    /// whole keymap upload, including the multi-action boundary used to refresh aliases.
    pub fn set_keys(&mut self, offset: usize, keys: &[u16]) -> Result<(), Rejected> {
        let end = offset
            .checked_add(keys.len())
            .filter(|&e| e <= self.custom.len())
            .ok_or(Rejected)?;
        if offset == 0 {
            self.pending_entry_end = 0;
        }
        for (i, &key) in keys.iter().enumerate() {
            let at = offset + i;
            self.transparency.set(at, key);
            self.custom[at] = aliases::store(key, &self.tables.multi_actions);
            if conversion::is_tap_hold(key) || (MULTI_ACTION..=54107).contains(&key) {
                self.pending_entry_end = at + 1;
            }
        }
        if self.entry_end <= end {
            self.entry_end = self.pending_entry_end;
        }
        self.keymap_dirty = true;
        Ok(())
    }

    pub fn set_multi_actions(&mut self, offset: usize, words: &[u16]) -> Result<(), Rejected> {
        let slot = self
            .tables
            .multi_actions
            .get_mut(offset..offset + words.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(words);
        self.entry_map_dirty = true;
        self.remap_remaining = Some(Remap::Keys(self.entry_end));
        Ok(())
    }

    pub fn set_macros(&mut self, offset: usize, bytes: &[u8]) -> Result<(), Rejected> {
        let slot = self
            .tables
            .macros
            .get_mut(offset..offset + bytes.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(bytes);
        self.macro_dirty = true;
        Ok(())
    }

    pub fn set_palette(&mut self, offset: usize, bytes: &[u8]) -> Result<(), Rejected> {
        let slot = self
            .tables
            .palette
            .get_mut(offset..offset + bytes.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(bytes);
        self.lighting.palette = true;
        Ok(())
    }

    pub fn set_colors(&mut self, offset: usize, bytes: &[u8]) -> Result<(), Rejected> {
        self.tables.colors.write(offset, bytes).ok_or(Rejected)?;
        self.lighting.colors = true;
        Ok(())
    }

    /// Chord upload: the first chord index, then entries.
    pub fn set_chords(&mut self, args: &[u16]) -> Result<(), Rejected> {
        if !(1..=289).contains(&args.len()) {
            return Err(Rejected);
        }
        crate::chords::upload(&mut self.tables.chords, args[0], &args[1..]);
        self.chord_dirty = true;
        Ok(())
    }

    pub fn set_mode(&mut self, mode: u8) -> Result<(), Rejected> {
        if !keyboards::BOARD.features.supports_effect(mode) {
            return Err(Rejected);
        }
        self.tables.mode = mode;
        self.lighting.mode = true;
        Ok(())
    }

    /// The user-facing key code at a keymap position.
    pub fn key(&self, index: usize) -> Option<u16> {
        self.custom.get(index).map(|&code| self.aliases.read(code))
    }

    pub fn multi_actions(&self) -> &[u16] {
        &self.tables.multi_actions
    }

    pub fn chords(&self) -> &[u16] {
        &self.tables.chords
    }

    pub fn macros(&self) -> &[u8] {
        &self.tables.macros
    }

    pub fn palette(&self) -> &[u8] {
        &self.tables.palette
    }

    pub fn colors(&self) -> &lighting::ColorMap {
        &self.tables.colors
    }

    pub fn mode(&self) -> u8 {
        self.tables.mode
    }

    /// Raw chord table words, as stored rather than in the upload form.
    pub fn set_chord_words(&mut self, offset: usize, words: &[u16]) -> Result<(), Rejected> {
        let slot = self
            .tables
            .chords
            .get_mut(offset..offset + words.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(words);
        self.chord_dirty = true;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejected;
